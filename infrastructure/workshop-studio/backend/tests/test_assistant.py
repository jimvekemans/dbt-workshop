"""The ask box: the index Claude reads, the keyword search behind it, what happens to Claude's reply, and the route."""
from __future__ import annotations

import json
import threading
from dataclasses import replace
from http.server import BaseHTTPRequestHandler, HTTPServer
from types import SimpleNamespace

import pytest
from fastapi.testclient import TestClient

from studio.assistant import Assistant, Reply, Suggestion, build_docs, build_index, keyword_search
from studio.catalog import load_catalog
from studio.main import create_app
from tests.conftest import FakeFeeder, scenario, write_catalog

pytestmark = pytest.mark.usefixtures("fake_registry")
HEADERS = {"X-Studio": "1"}


def skip_scenario() -> dict:
    sc = scenario("skip-one-table", title="One broken feed", tech=["dbt_daily_load_dbtignore", ".dbtignore"])
    sc["quiz"] = {"situation": "A feed arrives broken.", "question": "What do you do tonight?",
                  "options": [{"label": "Wait", "impact": "Late.", "tone": "bad"},
                              {"label": "Skip it", "impact": "On time.", "tone": "good", "platform": True}]}
    return sc


def night_flow() -> dict:
    sc = scenario("the-night", kind="flow", title="A night that follows rules", minutes=20)
    first = sc["demo"]["steps"][0]
    steps = []
    for sid, feature, tech in (("list", "Only what is listed", "selector daily_load"),
                               ("leave_out", "A broken table left out", "Variable disabled_dbt_models -> --exclude"),
                               ("all_on", None, None)):
        st = {**first, "id": sid, "title": f"Stage {sid}", "inputs": first.get("inputs", []) if sid == "list" else []}
        if feature:
            st.update(feature=feature, status="today", tech=tech)
        steps.append(st)
    sc["demo"]["steps"] = steps
    return sc


@pytest.fixture
def catalog(settings, tmp_path):
    directory = write_catalog(tmp_path / "ask", [skip_scenario(), night_flow(), scenario("demo-two")])
    return load_catalog(replace(settings, scenarios_dir=directory))


def test_index_names_every_id_and_the_presenters_fields(catalog):
    index = build_index(catalog)
    assert "SCENARIO id=skip-one-table" in index and "FLOW id=the-night" in index and "CHAPTER id=sources" in index
    assert "STAGE step=leave_out" in index and "Variable disabled_dbt_models -> --exclude" in index
    assert "dbt_daily_load_dbtignore" in index and "What do you do tonight?" in index
    assert "[[" not in index                                              # glossary markers are plain words here
    kinds = {(d.kind, d.id, d.step) for d in build_docs(catalog)}
    assert {("chapter", "sources", ""), ("scenario", "the-night", ""), ("stage", "the-night", "leave_out")} <= kinds


def test_keyword_search_finds_the_real_names(catalog):
    found = keyword_search(build_docs(catalog), "dynamic model excludes in the daily run")
    top = [(s.kind, s.id, s.step) for s in found[:3]]
    assert ("stage", "the-night", "leave_out") in top and ("scenario", "skip-one-table", "") in top
    assert found[0].why.startswith("Gevonden op: ")
    starts = {(s.id, s.step): s.start for s in found}
    assert starts[("the-night", "leave_out")] == "demo" and starts[("skip-one-table", "")] == "question"
    assert keyword_search(build_docs(catalog), "de het een") == []          # only stop words: nothing


def test_without_a_key_the_answer_is_a_keyword_search(settings, catalog):
    reply = Assistant(settings, catalog).ask("exclude")
    assert reply["source"] == "keywords" and "ANTHROPIC_API_KEY" in reply["note"] and reply["answer"] == ""
    assert reply["suggestions"][0]["step"] == "leave_out"


class FakeClaude:
    """Stands in for `anthropic.Anthropic`: remembers the request, answers with `reply` or raises it."""

    def __init__(self, reply, stop_reason="end_turn"):
        self.reply, self.stop_reason, self.requests = reply, stop_reason, []
        self.beta = SimpleNamespace(messages=SimpleNamespace(parse=self.parse))

    def parse(self, **request):
        self.requests.append(request)
        if isinstance(self.reply, Exception):
            raise self.reply
        return SimpleNamespace(stop_reason=self.stop_reason, parsed_output=self.reply)


def test_claudes_reply_is_checked_against_the_catalog(settings, catalog):
    fake = FakeClaude(Reply(answer=" Twee plaatsen. ", suggestions=[
        Suggestion(kind="stage", id="the-night", step="leave_out", why="Variable [[disabled_dbt_models]]", start="question"),
        Suggestion(kind="scenario", id="skip-one-table", step="ignored", why="b", start="question"),
        Suggestion(kind="scenario", id="made-up", step="", why="c", start="demo"),
        Suggestion(kind="stage", id="the-night", step="leave_out", why="again", start="demo"),
        Suggestion(kind="scenario", id="demo-two", step="", why="d", start="question"),
        Suggestion(kind="quiz", id="whatever", step="", why="e", start="scenario"),
    ]))
    assistant = Assistant(replace(settings, anthropic_api_key="k"), catalog, lambda s: fake)
    reply = assistant.ask("  excludes?  ", here="skip-one-table")
    assert reply["source"] == "claude" and reply["answer"] == "Twee plaatsen." and reply["note"] is None
    got = [(s["kind"], s["id"], s["step"], s["start"]) for s in reply["suggestions"]]
    assert got == [("stage", "the-night", "leave_out", "demo"),            # that stage has no question in this fixture
                   ("scenario", "skip-one-table", "", "question"),          # it has one
                   ("scenario", "demo-two", "", "scenario"),                # no question: the story instead
                   ("quiz", "", "", "scenario")]
    assert reply["suggestions"][0]["why"] == "Variable disabled_dbt_models"
    request = fake.requests[0]
    assert request["model"] == "claude-opus-5-5" and request["output_format"] is Reply
    assert request["system"][1]["cache_control"] == {"type": "ephemeral"} and "THE INDEX" in request["system"][1]["text"]
    assert request["messages"][0]["content"].startswith("excludes?") and "id=skip-one-table" in request["messages"][0]["content"]


@pytest.mark.parametrize("fake", [FakeClaude(RuntimeError("boom")), FakeClaude(None, stop_reason="refusal")])
def test_when_claude_fails_the_presenter_still_gets_results(settings, catalog, fake):
    reply = Assistant(replace(settings, anthropic_api_key="k"), catalog, lambda s: fake).ask("exclude")
    assert reply["source"] == "keywords" and "trefwoord" in reply["note"] and reply["suggestions"]


def test_the_real_client_sends_what_the_api_expects(settings, catalog):
    """The real SDK against a local stand-in for the API: the request it builds and the reply it parses."""
    seen = {}
    body = {"id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-5", "stop_reason": "end_turn",
            "stop_sequence": None, "usage": {"input_tokens": 1, "output_tokens": 1},
            "content": [{"type": "text", "text": json.dumps({"answer": "Hier.", "suggestions": [
                {"kind": "scenario", "id": "skip-one-table", "step": "", "why": "x", "start": "tech"}]})}]}

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self):
            seen["path"], seen["headers"] = self.path, dict(self.headers)
            seen["body"] = json.loads(self.rfile.read(int(self.headers["content-length"])))
            data = json.dumps(body).encode()
            self.send_response(200)
            self.send_header("content-type", "application/json")
            self.send_header("content-length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *args):
            pass

    server = HTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        import anthropic
        factory = lambda s: anthropic.Anthropic(api_key="test", base_url=f"http://127.0.0.1:{server.server_port}",  # noqa: E731
                                                max_retries=0, timeout=5)
        reply = Assistant(replace(settings, anthropic_api_key="test"), catalog, factory).ask("dbtignore")
    finally:
        server.shutdown()
    assert reply["source"] == "claude" and reply["suggestions"] == [
        {"kind": "scenario", "id": "skip-one-table", "step": "", "why": "x", "start": "tech"}]
    sent = seen["body"]
    assert seen["path"].startswith("/v1/messages") and "server-side-fallback-2026-07-01" in seen["headers"]["anthropic-beta"]
    assert sent["fallbacks"] == "default" and sent["output_config"]["effort"] == "low"
    assert sent["output_config"]["format"]["type"] == "json_schema" and "thinking" not in sent


@pytest.fixture
def client(settings, stack, tmp_path):
    directory = write_catalog(tmp_path / "ask", [skip_scenario(), night_flow()])
    app = create_app(replace(settings, scenarios_dir=directory), registry=False, feeder_factory=lambda: FakeFeeder(stack))
    with TestClient(app, base_url="http://localhost:8085") as c:
        app.state.engine.wait_idle(10)
        yield c


def test_ask_over_http(client):
    assert client.get("/api/catalog").json()["ask"] == {"claude": False, "model": None}
    assert client.post("/api/ask", json={"question": "exclude"}).status_code == 403          # no X-Studio header
    reply = client.post("/api/ask", json={"question": "exclude"}, headers=HEADERS).json()
    assert reply["source"] == "keywords" and reply["suggestions"][0]["id"] == "the-night"
    assert client.post("/api/ask", json={"question": ""}, headers=HEADERS).status_code == 422
