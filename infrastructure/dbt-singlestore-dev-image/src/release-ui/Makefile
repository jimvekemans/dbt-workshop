# release-ui: build and run the release hub as a local process, inspect it, sync the submodules.
#
#   make info         what is checked out, built and running
#   make submodules   sync + init (recursive) the submodules named in .gitmodules
#   make deploy       build (and the frontend, when frontend/ exists), then start `release serve`
#   make teardown     stop the hub (PURGE=1 also removes its clone, state and log)
#
# The same hub in Docker instead of a local process (Dockerfile + compose.yaml; no Rust or Node on the host):
#   make setup        build the image and start the container
#   make clean        stop and remove the container (keeps image, data volumes and config)
#   make clean-all    also remove the image and the data volumes (PURGE=1: and the config below $(DOCKER_DIR)/)
#
# `make help` lists every target and variable. Nothing here knows the layout of the submodules: they are read
# from .gitmodules and Cargo.toml, so it works before and after the submodule layout lands.
# The hub is plain HTTP and one process, not a service: no TLS, no signal handling (CLAUDE.md "Known gaps").

SHELL         := /bin/bash
.SHELLFLAGS   := -eu -o pipefail -c
.DEFAULT_GOAL := help
.NOTPARALLEL:

# ── Settings (override on the command line: make deploy PORT=9000) ───────────────────────────────────────────────
RUN_DIR    ?= .run
CONFIG     ?= $(RUN_DIR)/hub.toml
BIN        ?= target/release/vdp-release-ui
PKG        ?= vdp-release-ui-cli
CARGO      ?= cargo
BIND       ?= 127.0.0.1
PORT       ?= 8765
UI_DIR     ?= frontend/build
NODE_IMAGE ?= node:24-slim
NO_VAULT   ?=
VALIDATE   ?=
ARGS       ?=
REMOTE     ?=
PURGE      ?=
# Docker setup (make setup | clean | clean-all)
DOCKER_DIR ?= $(RUN_DIR)/docker
# The host user's ssh files the container may use for an ssh repo_url (those that exist are mounted read-only).
SSH_HOME   ?= $(HOME)/.ssh
SSH_FILES  ?= id_rsa id_ed25519 known_hosts
HUB_UID    ?= $(shell id -u)
HUB_GID    ?= $(shell id -g)
CARGO_BUILD_JOBS ?=
# The projects the hub releases for live next to this repository on its git host: their URLs are this repository's own
# remote (the branch's remote, else origin) with the last path segment replaced. Override per project when they do not.
GIT_REMOTE   ?= $(shell git config branch.$$(git branch --show-current).remote 2>/dev/null || echo origin)
DBT_URL      ?=
VAULTSPEED_URL ?=
# The organisation's Jira: the same for everyone, so the generated hub.toml files name it ([jira].base_url).
JIRA_URL     ?= https://issuetrackervdab.jira.com

PIDFILE     := $(RUN_DIR)/hub.pid
LOG         := $(RUN_DIR)/hub.log
HEALTH_HOST := $(if $(filter 0.0.0.0,$(BIND)),127.0.0.1,$(BIND))
URL         := http://$(HEALTH_HOST):$(PORT)

# Shell fragments. IS_UP: the pidfile names a live `release serve` process (not a recycled pid).
# PATH_DEPS: the path dependencies of Cargo.toml that live outside crates/ (the sibling workspace or the submodules).
# SUBMODULES: the paths declared in .gitmodules. ROW: a two-column printer for `info`.
IS_UP      = pid=$$(cat $(PIDFILE) 2>/dev/null || true); [ -n "$$pid" ] && kill -0 "$$pid" 2>/dev/null && [[ "$$(ps -p "$$pid" -o args= 2>/dev/null)" == *"release serve"* ]]
PATH_DEPS  = grep -ho 'path = "[^"]*"' Cargo.toml | sed 's/^path = "\(.*\)"$$/\1/' | grep -v '^crates/' | sort -u
SUBMODULES = git config -f .gitmodules --get-regexp '^submodule\..*\.path$$' 2>/dev/null | awk '{print $$2}'
# DC: docker compose with the settings above passed to compose.yaml.
DC         = BIND='$(BIND)' PORT='$(PORT)' DOCKER_DIR='$(DOCKER_DIR)' HUB_UID='$(HUB_UID)' HUB_GID='$(HUB_GID)' \
             CARGO_BUILD_JOBS='$(CARGO_BUILD_JOBS)' NODE_IMAGE='$(NODE_IMAGE)' docker compose -f compose.yaml $$([ -f $(DOCKER_DIR)/ssh.yaml ] && echo -f $(DOCKER_DIR)/ssh.yaml)
ROW        = row() { printf '  %-12s %s\n' "$$1" "$$2"; };

HAS_FRONTEND := $(wildcard frontend/package.json)
FRONTEND_SRC := $(if $(HAS_FRONTEND),$(shell find frontend/src frontend/static -type f 2>/dev/null) frontend/package.json frontend/package-lock.json frontend/svelte.config.js frontend/vite.config.ts)

.PHONY: help info submodules deps build frontend deploy start stop restart teardown logs setup clean clean-all

# ── help ─────────────────────────────────────────────────────────────────────────────────────────────────────────
help:
	@printf '%s\n' \
	  'release-ui' '' \
	  '  make info           what is checked out, built and running (read-only)' \
	  '  make submodules     git submodule sync + update --init --recursive (REMOTE=1: move to each branch tip)' \
	  '  make deploy         build, build the frontend if frontend/ exists, (re)start the hub in the background' \
	  '  make teardown       stop the hub; keeps $(RUN_DIR)/ (PURGE=1 removes its clone, state and log)' \
	  '' \
	  '  make build          cargo build --release for $(PKG) -> $(BIN)' \
	  '  make frontend       build frontend/ into frontend/build (host npm, else Docker $(NODE_IMAGE))' \
	  '  make start | stop | restart | logs' \
	  '' \
	  'In Docker instead (image from Dockerfile, container from compose.yaml; the host needs only Docker):' \
	  '  make setup          build the image (frontend and binary inside) and start the container on $(BIND):$(PORT)' \
	  '  make clean          stop and remove the container; keeps the image, the data volume and $(DOCKER_DIR)/' \
	  '  make clean-all      clean + remove the image and the data volume (clones, stored analyses, saved credentials);' \
	  '                      PURGE=1 also removes $(DOCKER_DIR)/ (hub.toml, secrets.env, ssh.yaml)' \
	  '  Logs: docker compose logs -f   Settings: $(DOCKER_DIR)/hub.toml   Secrets: $(DOCKER_DIR)/secrets.env' \
	  '  secrets.env: GITLAB_PAT (the hub signs in as you), JIRA_TOKEN, SMTP_PASSWORD; their account is your GitLab e-mail' \
	  '  Git over ssh: the container reuses $(SSH_HOME)/{$(SSH_FILES)} (read-only; SSH_HOME=, SSH_FILES= change that)' \
	  '' \
	  'Variables (current value):' \
	  '  BIND=$(BIND)  PORT=$(PORT)  CONFIG=$(CONFIG)  UI_DIR=$(UI_DIR)  RUN_DIR=$(RUN_DIR)' \
	  '  NO_VAULT=1      pass --no-vault (secrets from the dotenv file and the environment only)' \
	  '  VALIDATE=1      pass --validate (needs the dbt engine)' \
	  '  ARGS="..."      extra options for `release serve`, e.g. ARGS="--cors-origin http://localhost:5173"' \
	  '  BIN, PKG, CARGO where the binary comes from; a different CLI (e.g. with an extension) can be deployed too' \
	  '  JIRA_URL=$(JIRA_URL)   [jira].base_url of a hub.toml this Makefile writes' \
	  '' \
	  'The first deploy writes $(RUN_DIR)/hub.toml (repo_dir and state_dir below $(RUN_DIR)/); edit it for the real' \
	  'repo_url, auth, [notify] and so on (.agents/skills/vdp-release-ui/references/config.md). Use CONFIG=FILE for your own.'

# ── info ─────────────────────────────────────────────────────────────────────────────────────────────────────────
info:
	@$(ROW) echo 'Repository'; \
	  row dir "$(CURDIR)"; \
	  branch=$$(git symbolic-ref --short -q HEAD || echo '(detached)'); dirty=''; \
	  [ -z "$$(git status --porcelain)" ] || dirty=' (uncommitted changes)'; \
	  row branch "$$branch @ $$(git rev-parse --short HEAD)$$dirty"; \
	  up=$$(git rev-parse --abbrev-ref '@{upstream}' 2>/dev/null || true); \
	  if [ -n "$$up" ]; then \
	    set -- $$(git rev-list --left-right --count "HEAD...$$up"); \
	    row upstream "$$up: $$1 ahead, $$2 behind (as last fetched; 'git fetch' to refresh)"; \
	  else row upstream '(none)'; fi; \
	  echo; echo 'Submodules'; \
	  if [ ! -f .gitmodules ]; then echo '  none declared (no .gitmodules)'; else \
	    for p in $$($(SUBMODULES)); do \
	      name=$$(git config -f .gitmodules --get-regexp '^submodule\..*\.path$$' | awk -v p="$$p" '$$2==p {sub(/^submodule\./,"",$$1); sub(/\.path$$/,"",$$1); print $$1}'); \
	      url=$$(git config -f .gitmodules "submodule.$$name.url"); \
	      br=$$(git config -f .gitmodules "submodule.$$name.branch" || echo '-'); \
	      if ! git ls-files -s -- "$$p" | grep -q '^160000'; then state='declared, but no commit is pinned in this checkout'; \
	      else \
	        line=$$(git submodule status -- "$$p"); c=$${line:0:1}; sha=$${line:1:7}; \
	        case "$$c" in \
	          -) state='not initialised (make submodules)';; \
	          +) state="at $$sha (differs from the pinned commit)";; \
	          U) state="at $$sha (merge conflict)";; \
	          *) state="at $$sha";; \
	        esac; \
	      fi; \
	      row "$$p" "$$state"; row '' "$$url (branch $$br)"; \
	    done; \
	  fi; \
	  echo; echo 'Build'; \
	  row cargo "$$($(CARGO) --version 2>/dev/null || echo 'not found')  (pinned: $$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml))"; \
	  missing=0; for p in $$($(PATH_DEPS)); do [ -f "$$p/Cargo.toml" ] || { missing=$$((missing+1)); echo "  !! missing path dependency $$p"; }; done; \
	  if [ $$missing = 0 ]; then row path-deps 'all present'; else row path-deps "$$missing missing: run 'make submodules'"; fi; \
	  if [ -x "$(BIN)" ]; then row binary "$(BIN)  ($$($(BIN) --version 2>/dev/null || echo '?'), built $$(date -r $(BIN) '+%F %T'))"; else row binary "$(BIN) (not built: make build)"; fi; \
	  if [ -f frontend/package.json ]; then \
	    if [ -f "$(UI_DIR)/index.html" ]; then row frontend "$(UI_DIR)  (built $$(date -r $(UI_DIR)/index.html '+%F %T'))"; else row frontend "frontend/ present, $(UI_DIR) not built (make frontend)"; fi; \
	  else row frontend 'none in this checkout (API only)'; fi; \
	  echo; echo 'Deployment'; \
	  row config "$(CONFIG)$$([ -f $(CONFIG) ] || echo '  (written by the first deploy)')"; \
	  row listen "$(BIND):$(PORT)  ->  $(URL)/api/v1/status"; \
	  row log "$(LOG)"; \
	  if $(IS_UP); then \
	    row process "running, pid $$pid, up $$(ps -p $$pid -o etime= | tr -d ' ')"; \
	    if st=$$(curl -fsS --max-time 3 "$(URL)/api/v1/status" 2>&1); then row status "$$(printf '%s' "$$st" | head -c 400)"; else row status "no answer from $(URL): $$st"; fi; \
	  elif [ -f $(PIDFILE) ]; then row process 'not running (stale pidfile)'; \
	  else row process 'not running'; fi

# ── submodules ───────────────────────────────────────────────────────────────────────────────────────────────────
submodules:
	@[ -f .gitmodules ] || { echo 'no .gitmodules: nothing to sync'; exit 0; }
	@echo '==> git submodule sync --recursive'
	@git submodule sync --recursive
	@echo '==> git submodule update --init --recursive$(if $(REMOTE), --remote)'
	@git submodule update --init --recursive $(if $(REMOTE),--remote)
	@bad=0; for p in $$($(SUBMODULES)); do \
	    if [ -z "$$(ls -A "$$p" 2>/dev/null)" ]; then echo "!! $$p is still empty: no commit is pinned for it in this checkout (pull, or 'git submodule add')"; bad=1; fi; \
	  done; \
	  git submodule status --recursive; \
	  $(if $(REMOTE),echo "(--remote moved the submodules to their branch tips: 'git status' shows them modified; commit the new pins if wanted)";) \
	  [ $$bad = 0 ]

# ── build ────────────────────────────────────────────────────────────────────────────────────────────────────────
deps:
	@missing=0; for p in $$($(PATH_DEPS)); do [ -f "$$p/Cargo.toml" ] || { echo "missing path dependency: $$p"; missing=1; }; done; \
	  [ $$missing = 0 ] || { echo "run 'make submodules' (or put the sibling workspace in place)"; exit 1; }

build: deps
	@echo '==> $(CARGO) build --release --locked -p $(PKG)'
	@$(CARGO) build --release --locked -p $(PKG)

frontend:
	@[ -n "$(HAS_FRONTEND)" ] || { echo 'no frontend/ in this checkout'; exit 1; }
	@$(MAKE) --no-print-directory frontend/build/index.html

frontend/build/index.html: $(FRONTEND_SRC)
	@echo '==> building the frontend'
	@if command -v npm >/dev/null 2>&1; then \
	    cd frontend && npm ci && npm run build; \
	  else \
	    echo '    (no host npm: using Docker $(NODE_IMAGE))'; \
	    docker run --rm -u "$$(id -u):$$(id -g)" -e HOME=/tmp -v "$(CURDIR)/frontend:/app" -w /app $(NODE_IMAGE) sh -c 'npm ci && npm run build'; \
	  fi
	@touch $@

# ── deploy / teardown ────────────────────────────────────────────────────────────────────────────────────────────
deploy: build $(if $(HAS_FRONTEND),frontend/build/index.html) stop start

# A first-time config for the local run. Never overwritten: edit it.
$(RUN_DIR)/hub.toml:
	@mkdir -p $(RUN_DIR)
	@printf '%s\n' \
	  '# Written by `make deploy` for a local run. Yours to edit; `make` never overwrites it.' \
	  '# Every key: .agents/skills/vdp-release-ui/references/config.md' \
	  '[release_hub]' \
	  'repo_dir  = "$(CURDIR)/$(RUN_DIR)/clone"' \
	  'state_dir = "$(CURDIR)/$(RUN_DIR)/state"' \
	  '# repo_url = "git@git.example.com:vdp/dbt-vdp.git"   # the repository to release from' \
	  '# auth     = "none"                                   # local tests only: anyone reaching the hub can release' \
	  '' \
	  '[jira]' \
	  'base_url = "$(JIRA_URL)"' \
	  > $@
	@echo "==> wrote $@ (placeholder repo_url: set the real one before cloning)"

start: $(CONFIG)
	@mkdir -p $(RUN_DIR)
	@[ -x "$(BIN)" ] || { echo "no binary at $(BIN): run 'make build'"; exit 1; }
	@if $(IS_UP); then echo "already running (pid $$pid); 'make restart' to replace it"; exit 0; fi; \
	  ui=""; \
	  if [ -f "$(UI_DIR)/index.html" ]; then ui="--ui-dir $(UI_DIR)"; else echo "    (no $(UI_DIR)/index.html: serving the API only)"; fi; \
	  echo "==> starting: $(BIN) release serve --bind $(BIND) --port $(PORT) $$ui"; \
	  { echo; echo "---- $$(date '+%F %T') start ----"; } >> $(LOG); \
	  nohup $(BIN) $(if $(NO_VAULT),--no-vault) --config "$(CONFIG)" release serve --bind $(BIND) --port $(PORT) $$ui $(if $(VALIDATE),--validate) $(ARGS) >> $(LOG) 2>&1 & \
	  echo $$! > $(PIDFILE); pid=$$(cat $(PIDFILE)); \
	  for i in $$(seq 1 50); do \
	    if ! kill -0 $$pid 2>/dev/null; then echo "!! the hub exited; last log lines:"; tail -n 15 $(LOG); rm -f $(PIDFILE); exit 1; fi; \
	    if curl -fsS --max-time 2 -o /dev/null "$(URL)/api/v1/status" 2>/dev/null; then \
	      echo "==> up (pid $$pid): $(URL)/api/v1/status   log: $(LOG)"; exit 0; fi; \
	    sleep 0.3; \
	  done; \
	  echo "!! no answer from $(URL) after 15 s (pid $$pid still running); see $(LOG)"; exit 1

stop:
	@if $(IS_UP); then \
	    echo "==> stopping the hub (pid $$pid)"; kill "$$pid"; \
	    for i in $$(seq 1 50); do kill -0 "$$pid" 2>/dev/null || break; sleep 0.2; done; \
	    if kill -0 "$$pid" 2>/dev/null; then echo '    still running after 10 s: SIGKILL'; kill -9 "$$pid"; fi; \
	  else echo 'hub not running'; fi; \
	  rm -f $(PIDFILE)

restart: stop start

teardown: stop
	@if [ -n "$(PURGE)" ]; then \
	    case "$(RUN_DIR)" in ''|/|.|..) echo "refusing to purge with RUN_DIR='$(RUN_DIR)'"; exit 1;; esac; \
	    echo "==> removing $(RUN_DIR)/clone, $(RUN_DIR)/state and $(LOG)"; rm -rf "$(RUN_DIR)/clone" "$(RUN_DIR)/state" "$(LOG)"; \
	  else echo "kept $(RUN_DIR)/ (clone, stored analyses, log, hub.toml); PURGE=1 removes the clone, state and log"; fi

logs:
	@[ -f $(LOG) ] || { echo 'no log yet: make deploy'; exit 1; }
	@tail -n 50 -f $(LOG)

# ── docker: setup / clean / clean-all ────────────────────────────────────────────────────────────────────────────
# The same hub as `deploy`, but built and run by Docker: the image holds the binary and the built frontend, the clone
# and the state live in the named volume release_ui_data. It does not touch $(RUN_DIR)/hub.toml,
# $(RUN_DIR)/clone or $(RUN_DIR)/state of the local setup.

docker-check:
	@command -v docker >/dev/null 2>&1 || { echo 'docker not found'; exit 1; }
	@docker compose version >/dev/null 2>&1 || { echo 'the docker compose plugin is missing'; exit 1; }

# A first-time config for the container, with the repositories derived from this repository's remote (see GIT_REMOTE).
# Never overwritten: edit it ([notify], [jira], auth, ...), or delete it to have it written again.
$(DOCKER_DIR)/hub.toml:
	@url=$$(git remote get-url '$(GIT_REMOTE)' 2>/dev/null) || { echo "no git remote '$(GIT_REMOTE)': set GIT_REMOTE=<name>, or DBT_URL and VAULTSPEED_URL"; exit 1; }; \
	  case "$$url" in *://*:*@*) echo "the remote has credentials in its URL: set DBT_URL and VAULTSPEED_URL instead"; exit 1;; esac; \
	  base=$$(printf '%s' "$$url" | sed -E 's#[^/:]+$$##'); \
	  dbt='$(DBT_URL)'; [ -n "$$dbt" ] || dbt="$${base}dbt-vdp.git"; \
	  vs='$(VAULTSPEED_URL)'; [ -n "$$vs" ] || vs="$${base}vaultspeed-automation-framework.git"; \
	  mkdir -p $(DOCKER_DIR); \
	  printf '%s\n' \
	    '# Written by `make setup` for the Docker run: the repositories the hub releases for, taken from this' \
	    "# repository's remote $(GIT_REMOTE). Yours to edit; \`make\` never overwrites it (delete it to get it written again)." \
	    '# Every key: .agents/skills/vdp-release-ui/references/config.md and vaultspeed-extension.md' \
	    '' \
	    '[release_hub]' \
	    "repo_url  = \"$$dbt\"" \
	    'repo_dir  = "/data/dbt-vdp"' \
	    'state_dir = "/data/state"' \
	    '# auth    = "none"      # local tests only: anyone reaching the hub can release' \
	    '' \
	    '[release_hub.vaultspeed]' \
	    "repo_url = \"$$vs\"" \
	    'repo_dir = "/data/vaultspeed"' \
	    '# enabled = false        # serve the dbt releases only' \
	    '' \
	    '[jira]' \
	    'base_url = "$(JIRA_URL)"' \
	    '' \
	    '# Secrets go in secrets.env next to this file: GITLAB_PAT (the hub signs in as you), JIRA_TOKEN, SMTP_PASSWORD.' \
	    '# Their account is your GitLab e-mail. The mail server, when it is not the default:' \
	    '# [notify]' \
	    '# smtp_host = "smtp.gmail.com"                  # the default, with port 587 and STARTTLS' \
	    '# default_recipients = ["person1@example.com"]' \
	    > $@; \
	  echo "==> wrote $@:"; sed -n '/^repo_url/p' $@ | sed 's/^/    /'

# The host's ssh keys and known_hosts, bind-mounted read-only into the container (only the files that exist; nothing is
# copied, and the rest of ~/.ssh stays out). Written again on every setup. The container user has the host user's uid,
# so ssh accepts the key's owner and mode. A key with a passphrase cannot be used: there is no ssh-agent in the container.
.PHONY: $(DOCKER_DIR)/ssh.yaml
$(DOCKER_DIR)/ssh.yaml:
	@mkdir -p $(DOCKER_DIR); mounted=''; : > $@.tmp; \
	  for f in $(SSH_FILES); do \
	    if [ -f "$(SSH_HOME)/$$f" ]; then \
	      [ -n "$$mounted" ] || printf '%s\n' 'services:' '  release-ui:' '    volumes:' > $@.tmp; \
	      printf '      - "%s:/home/hub/.ssh/%s:ro"\n' "$(SSH_HOME)/$$f" "$$f" >> $@.tmp; mounted="$$mounted $$f"; \
	    fi; \
	  done; \
	  if [ -n "$$mounted" ]; then mv $@.tmp $@; echo "==> ssh files for the container:$$mounted (from $(SSH_HOME))"; \
	  else rm -f $@.tmp $@; echo "!! none of $(SSH_FILES) in $(SSH_HOME): an ssh repo_url cannot be cloned (SSH_HOME=, SSH_FILES=)"; fi; \
	  case " $$mounted " in *" known_hosts "*) ;; *) [ -z "$$mounted" ] || echo "!! no known_hosts: ssh will refuse an unknown git host (run 'ssh <host>' once on this machine)";; esac

setup: docker-check deps $(DOCKER_DIR)/hub.toml
	@$(MAKE) --no-print-directory $(DOCKER_DIR)/ssh.yaml
	@if $(IS_UP); then echo "!! the local hub (pid $$pid) is running: 'make stop' first, or use another PORT"; exit 1; fi
	@echo '==> docker compose up -d --build (the first build compiles the Rust workspace: several minutes; the container is always recreated, so edits of hub.toml and secrets.env apply)'
	@$(DC) up -d --build --force-recreate --wait --wait-timeout 120
	@echo "==> up: $(URL)/api/v1/status   config: $(DOCKER_DIR)/hub.toml   logs: docker compose logs -f"
	@echo "    (edited hub.toml or secrets.env? 'make setup' again recreates the container with them)"

clean: docker-check
	@echo '==> removing the container (image, the volume release_ui_data and $(DOCKER_DIR)/ are kept)'
	@$(DC) down --remove-orphans

clean-all: docker-check
	@echo '==> removing the container, the image release-ui:local and the volume release_ui_data'
	@$(DC) down --remove-orphans --volumes --rmi all
	@if [ -n "$(PURGE)" ]; then \
	    case "$(DOCKER_DIR)" in ''|/|.|..) echo "refusing to purge with DOCKER_DIR='$(DOCKER_DIR)'"; exit 1;; esac; \
	    echo "==> removing $(DOCKER_DIR)/"; rm -rf "$(DOCKER_DIR)"; \
	  else echo "kept $(DOCKER_DIR)/ (hub.toml, secrets.env, ssh.yaml); PURGE=1 removes it"; fi
	@echo "    BuildKit's cache (cargo registry, npm) is kept for a faster rebuild; 'docker builder prune' clears it"
