"""Tests of singlestore_backend.py. They need SQLAlchemy and Airflow, so they run in the Airflow image; the command is in
PLAYBOOK.md, section 6 (wired into the stack, `make test` ran them: see stack.patch)."""
from __future__ import annotations

import unittest
import warnings

from sqlalchemy import (Boolean, CheckConstraint, Column, ForeignKey, Index, Integer, LargeBinary, MetaData, String, Table,
                        UniqueConstraint, delete, func, select, text, tuple_)
from sqlalchemy.dialects import mysql
from sqlalchemy.schema import CreateIndex, CreateTable
from sqlalchemy.sql.expression import ReleaseSavepointClause

import singlestore_backend as backend

DIALECT = mysql.dialect()


def sql(statement) -> str:
    return " ".join(str(statement.compile(dialect=DIALECT)).split())


def table(name: str, *items) -> Table:
    return Table(name, MetaData(), *items)


class PlanTests(unittest.TestCase):
    def test_a_table_with_only_a_primary_key_is_sharded_on_it(self):
        plan = backend.Plan(table("t1", Column("id", Integer, primary_key=True), Column("v", String(10))))
        self.assertEqual((plan.shard, plan.keep_pk, plan.dropped), (("id",), True, []))

    def test_a_table_without_any_unique_key_gets_no_shard_key(self):
        self.assertEqual(backend.Plan(table("t2", Column("v", String(10)))).shard, ())

    def test_the_natural_keys_decide_when_id_shares_no_column_with_them(self):
        t = table("t3", Column("id", Integer, primary_key=True), Column("dag_id", String(10), nullable=False),
                  Column("run_id", String(10), nullable=False), Column("day", String(10)),
                  UniqueConstraint("dag_id", "run_id"), UniqueConstraint("dag_id", "day"))
        plan = backend.Plan(t)
        self.assertEqual((plan.shard, plan.keep_pk, plan.dropped), (("dag_id",), False, []))

    def test_natural_keys_without_a_common_column_keep_the_first_and_drop_the_rest(self):
        t = table("t4", Column("id", Integer, primary_key=True), Column("username", String(10), nullable=False, unique=True),
                  Column("email", String(10), nullable=False, unique=True))
        plan = backend.Plan(t)
        self.assertEqual((plan.shard, plan.keep_pk, plan.dropped), (("username",), False, [("email",)]))
        self.assertTrue(plan.enforces(("username",)))
        self.assertFalse(plan.enforces(("email",)))

    def test_a_composite_primary_key_keeps_the_single_column_key_it_contains(self):
        t = table("t5", Column("name", String(10), primary_key=True), Column("uri", String(10), primary_key=True),
                  Index("u_name", "name", unique=True), Index("u_uri", "uri", unique=True))
        plan = backend.Plan(t)
        self.assertEqual((plan.shard, plan.keep_pk, plan.dropped), (("name",), True, [("uri",)]))

    def test_columns_airflow_updates_stay_out_of_the_shard_key(self):
        t = table("t6", Column("id", Integer, primary_key=True), Column("dag_id", String(10), nullable=False),
                  Column("task_id", String(10), nullable=False), Column("region_index", Integer, nullable=False),
                  Column("try_number", Integer, nullable=False), Column("working_set", Boolean),
                  UniqueConstraint("dag_id", "task_id", "region_index", "try_number"),
                  UniqueConstraint("dag_id", "task_id", "region_index", "working_set"))
        self.assertEqual(backend.Plan(t).shard, ("dag_id", "task_id"))


class CreateTableTests(unittest.TestCase):
    def setUp(self):
        backend._plans.clear()
        meta = MetaData()
        Table("parent", meta, Column("id", Integer, primary_key=True))
        self.child = Table(
            "child", meta, Column("id", Integer, primary_key=True),
            Column("parent_id", Integer, ForeignKey("parent.id", ondelete="CASCADE"), nullable=False),
            Column("name", String(20), nullable=False), Column("mail", String(20), nullable=False),
            Column("region_id", LargeBinary(16), nullable=False, server_default=text("(UNHEX('00000000000000000000000000000000'))")),
            Column("amount", Integer), UniqueConstraint("parent_id", "name", name="child_uq"),
            CheckConstraint("amount >= 0", name="child_amount_ck"),
            Index("child_mail_uq", "mail", unique=True), Index("child_lower_uq", func.lower(Column("name", String(20))), unique=True),
            Index("child_amount_idx", "amount"))
        self.ddl = sql(CreateTable(self.child))

    def test_it_is_a_rowstore_table_sharded_inside_its_unique_keys(self):
        self.assertTrue(self.ddl.startswith("CREATE ROWSTORE TABLE child ("), self.ddl)
        self.assertIn("SHARD KEY (parent_id, name)", self.ddl)
        self.assertIn("CONSTRAINT child_uq UNIQUE (parent_id, name)", self.ddl)

    def test_what_singlestore_refuses_is_left_out(self):
        for refused in ("FOREIGN KEY", "CHECK", "PRIMARY KEY", "UNHEX"):
            self.assertNotIn(refused, self.ddl)
        self.assertIn("DEFAULT 0x00000000000000000000000000000000", self.ddl)

    def test_keys_that_cannot_stay_unique_become_indexes_inside_create_table(self):
        self.assertIn("KEY child_id (id)", self.ddl)
        self.assertIn("KEY child_mail_uq (mail)", self.ddl)
        self.assertNotIn("UNIQUE KEY child_mail_uq", self.ddl)

    def test_unique_and_expression_indexes_are_not_created_afterwards(self):
        made = {i.name: sql(CreateIndex(i)) for i in self.child.indexes}
        self.assertEqual(made["child_mail_uq"], backend.NOOP)
        self.assertEqual(made["child_lower_uq"], backend.NOOP)
        self.assertEqual(made["child_amount_idx"], "CREATE INDEX child_amount_idx ON child (amount)")


class StatementTests(unittest.TestCase):
    def setUp(self):
        meta = MetaData()
        self.run = Table("dag_run", meta, Column("dag_id", String(10)), Column("run_id", String(10)))
        self.ti = Table("task_instance", meta, Column("id", String(32)), Column("dag_id", String(10)), Column("run_id", String(10)),
                        Column("task_id", String(10)), Column("region_id", LargeBinary(16)), Column("region_index", Integer))
        self.region = Table("dynamic_region", meta, Column("id", LargeBinary(16)), Column("node_id", String(10)))

    def test_delete_with_a_second_table(self):
        statement = delete(self.ti).where(self.ti.c.dag_id == self.run.c.dag_id, self.run.c.run_id == "x")
        self.assertTrue(sql(statement).startswith("DELETE task_instance FROM task_instance, dag_run WHERE"), sql(statement))

    def test_a_tuple_in_a_subquery_becomes_exists(self):
        inner = select(self.ti.c.dag_id, self.ti.c.run_id).distinct()
        text_ = sql(select(self.run.c.dag_id).where(tuple_(self.run.c.dag_id, self.run.c.run_id).in_(inner)))
        self.assertIn("WHERE EXISTS (SELECT 1 FROM (SELECT DISTINCT", text_)
        self.assertNotIn(") IN (", text_)

    def test_release_savepoint_does_nothing(self):
        self.assertEqual(sql(ReleaseSavepointClause("sa_savepoint_1")), backend.NOOP)

    def test_a_row_lock_survives_on_one_table_only(self):
        self.assertTrue(sql(select(self.ti.c.id).with_for_update()).endswith("FOR UPDATE"))
        joined = select(self.ti.c.id).join(self.run, self.ti.c.dag_id == self.run.c.dag_id).with_for_update()
        self.assertNotIn("FOR UPDATE", sql(joined))

    def test_the_region_lookup_of_a_row_becomes_a_column_test(self):
        own = (select(self.region.c.id).where(self.region.c.id == self.ti.c.region_id, self.region.c.node_id == self.ti.c.task_id)
               .correlate(self.ti).exists())
        text_ = sql(select(self.ti.c.id).where(own).order_by(own))
        self.assertNotIn("dynamic_region", text_)
        self.assertIn("task_instance.region_id != %s", text_)

    def test_other_exists_subqueries_stay_as_they_are(self):
        from_region = select(self.ti.c.id).where(self.ti.c.region_id == self.region.c.id).correlate(self.region).exists()
        self.assertIn("EXISTS (SELECT task_instance.id", sql(select(self.region.c.id).where(from_region)))
        standalone = select(self.region.c.id).where(self.region.c.node_id == "t").exists()
        self.assertIn("EXISTS (SELECT dynamic_region.id", sql(select(standalone)))


class AirflowSchemaTests(unittest.TestCase):
    """The rule itself, on every table Airflow and the FAB auth manager define."""

    @classmethod
    def setUpClass(cls):
        warnings.simplefilter("ignore")
        from airflow.models.base import Base
        from airflow.utils.db import import_all_models

        import_all_models()
        import airflow.providers.fab.auth_manager.models  # noqa: F401
        from airflow.providers.fab.auth_manager.models import metadata as fab

        cls.tables = [*Base.metadata.tables.values(), *fab.tables.values()]

    def test_every_unique_key_that_stays_contains_the_shard_key(self):
        self.assertGreater(len(self.tables), 60)
        for t in self.tables:
            plan = backend.Plan(t)
            keys = [cols for _, cols in backend.unique_keys(t) if plan.enforces(cols)]
            if plan.keep_pk and len(t.primary_key.columns):
                keys.append(tuple(c.name for c in t.primary_key.columns))
            self.assertTrue(keys, f"{t.name} keeps no unique key at all")
            for cols in keys:
                self.assertLessEqual(set(plan.shard), set(cols), f"{t.name}: shard key {plan.shard} is not inside {cols}")

    def test_only_these_unique_keys_are_given_up(self):
        dropped = {t.name: backend.Plan(t).dropped for t in self.tables if backend.Plan(t).dropped}
        self.assertEqual(dropped, {
            "ab_register_user": [("email",)], "ab_user": [("email",)], "asset_active": [("uri",)],
            "connection_test_request": [("active_connection_id",)], "dynamic_region": [("slot_key",)],
        })

    def test_every_create_table_compiles(self):
        backend._plans.clear()
        for t in self.tables:
            ddl = sql(CreateTable(t))
            self.assertTrue(ddl.startswith("CREATE ROWSTORE TABLE"), t.name)
            self.assertNotIn("FOREIGN KEY", ddl)


if __name__ == "__main__":
    unittest.main()
