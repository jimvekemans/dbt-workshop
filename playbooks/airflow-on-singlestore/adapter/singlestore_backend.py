"""Airflow's metadata database on SingleStore: table rules and statement rewrites.

SingleStore speaks the MySQL protocol, so Airflow connects with its MySQL driver and SQLAlchemy's MySQL dialect. It is
not MySQL: Airflow's own `airflow db migrate` stops at its first table, and its services send statements SingleStore
refuses. This module is loaded into every Airflow process (`airflow_local_settings.py` next to it) and changes what
SQLAlchemy writes for the MySQL dialect. Tested with Airflow 3.4.0 on SingleStore 9.x (engine of singlestoredb-dev
0.2.92); `PLAYBOOK.md` next to this folder lists every difference found and what is given up.

Tables (CREATE TABLE of Airflow and of the FAB auth manager):

1. Every unique key of a table must contain its shard key. The shard key becomes columns that the unique keys of the
   table have in common (`Plan`). Where the surrogate primary key `id` shares no column with the natural unique keys,
   `id` becomes a plain index (it stays unique by construction: auto-increment or a generated UUID) and the natural
   keys decide. Where the natural keys share no column either, the largest group stays unique and the others become
   plain indexes: the database no longer refuses a duplicate there.
2. No foreign keys and no check constraints: they are left out (so nothing is deleted "on cascade" by the database).
3. A unique index cannot be added to an existing table: unique indexes move into CREATE TABLE. No index on an
   expression.
4. A column default is a constant, not an expression.
5. Rowstore tables (row locks, updates of key columns), not the columnstore default.

`AIRFLOW_SINGLESTORE_TABLES=reference` creates every table as a reference table instead: no shard key, so every unique
key and primary key stays as Airflow defines it. Never mix the two in one database: a statement that joins a
reference table with a sharded one inside a transaction is refused (error 1749), and so is a DELETE from a reference
table with a subquery on a sharded one (error 1706).

Statements: see the second half of this file.
"""
from __future__ import annotations

import logging
import os
import re
from uuid import UUID

from sqlalchemy import CheckConstraint, Index, PrimaryKeyConstraint, UniqueConstraint, and_, exists, literal, literal_column, select
from sqlalchemy.dialects.mysql.base import MySQLCompiler
from sqlalchemy.ext.compiler import compiles
from sqlalchemy.schema import AddConstraint, CreateIndex, CreateTable, DropConstraint, ForeignKeyConstraint
from sqlalchemy.sql import functions, operators, visitors
from sqlalchemy.sql.dml import Delete
from sqlalchemy.sql.elements import BinaryExpression, ColumnElement, Tuple
from sqlalchemy.sql.expression import ReleaseSavepointClause
from sqlalchemy.sql.selectable import Exists, Join, SelectBase

log = logging.getLogger(__name__)
NOOP = "SELECT 1"
# MySQL 8 writes a computed default as DEFAULT (expression); SingleStore takes constants only
_UNHEX_DEFAULT = re.compile(r"DEFAULT \(UNHEX\('([0-9A-Fa-f]*)'\)\)")


def _index_columns(index: Index) -> tuple[str, ...] | None:
    """Column names of an index, or None when it is built on an expression (e.g. lower(username))."""
    names = []
    for expr in index.expressions:
        if isinstance(expr, functions.FunctionElement) or not hasattr(expr, "name") or not isinstance(expr, ColumnElement):
            return None
        names.append(expr.name)
    return tuple(names) if all(n in index.table.c for n in names) else None


def unique_keys(table) -> list[tuple[str, tuple[str, ...]]]:
    """Every unique key of a table except the primary key: named constraints, `unique=True` columns and indexes."""
    keys = []
    for constraint in table.constraints:
        if isinstance(constraint, UniqueConstraint):
            keys.append((constraint.name or "unique", tuple(c.name for c in constraint.columns)))
    for index in table.indexes:
        if index.unique and (cols := _index_columns(index)):
            keys.append((index.name, cols))
    return keys


# Columns of unique keys that Airflow updates on existing rows: the place of a mapped task (set when the task expands),
# the try counter and the marker of the current try.
VOLATILE = frozenset({"region_index", "region_id", "map_index", "try_number", "working_set"})


# "sharded" (default) or "reference": every table a reference table (no shard key, every key kept)
TABLES = os.environ.get("AIRFLOW_SINGLESTORE_TABLES", "sharded").strip().lower() or "sharded"


class Plan:
    """How one table is created: its shard key and which unique keys the database can still enforce.

    Every unique key that stays must contain the shard key, so the shard key is what a group of unique keys has in
    common. The group is chosen to keep as many keys as possible, natural keys before the surrogate `id`. A unique key
    outside the group becomes a plain index: the database no longer refuses a duplicate there (`dropped`).
    """

    def __init__(self, table):
        pk = tuple(c.name for c in table.primary_key.columns)
        natural: list[tuple[str, ...]] = []
        for _, cols in unique_keys(table):
            if cols not in natural and set(cols) != set(pk):
                natural.append(cols)
        # a fixed order, so equal groups always give the same table: keys without empty-able columns first, then the
        # order of the columns in the table (username before email)
        position = {c.name: n for n, c in enumerate(table.columns)}
        natural.sort(key=lambda cols: (any(table.c[c].nullable for c in cols), min(position[c] for c in cols), cols))
        self.keep_pk = True
        self.dropped: list[tuple[str, ...]] = []
        if TABLES == "reference" or (not pk and not natural):   # no unique key at all: SingleStore spreads the rows itself
            self.shard: tuple[str, ...] = ()
            return
        surrogate = pk == ("id",) and bool(natural)
        seeds = natural if surrogate else ([pk] if pk else []) + natural
        candidates = ([pk] if pk else []) + natural
        best: tuple[int, set[str], list[tuple[str, ...]]] | None = None
        for seed in seeds:
            common, kept = set(seed), [seed]
            for cols in candidates:
                if cols is not seed and common & set(cols):
                    common &= set(cols)
                    kept.append(cols)
            if best is None or len(kept) > best[0]:
                best = (len(kept), common, kept)
        _, common, kept = best
        self.keep_pk = not pk or pk in kept
        self.dropped = [cols for cols in natural if cols not in kept]
        # A shard key column can never be updated ("Shard-key-affecting columns cannot be updated"), and the shard key
        # only has to be part of the unique keys, not all of what they share. So leave out the columns Airflow rewrites
        # (VOLATILE) and prefer the ones that are never empty, in the table's own order.
        ordered = [c.name for c in table.columns if c.name in common]
        stable = [n for n in ordered if n not in VOLATILE] or ordered
        solid = [n for n in stable if not table.c[n].nullable]
        self.shard = tuple(solid or stable)

    def enforces(self, cols) -> bool:
        return tuple(cols) not in self.dropped

    def __repr__(self):
        text = f"shard key ({', '.join(self.shard)})" if self.shard else "no shard key"
        if not self.keep_pk:
            text += ", id as index"
        for cols in self.dropped:
            text += f", unique ({', '.join(cols)}) as index"
        return text


_plans: dict[str, Plan] = {}


def plan_for(table) -> Plan:
    key = f"{table.schema}.{table.name}"
    if key not in _plans:
        _plans[key] = Plan(table)
    return _plans[key]


@compiles(ForeignKeyConstraint, "mysql")
def _no_foreign_key(element, compiler, **kw):
    return None


@compiles(CheckConstraint, "mysql")
def _no_check_constraint(element, compiler, **kw):
    return None


@compiles(AddConstraint, "mysql")
def _add_constraint(element, compiler, **kw):
    if isinstance(element.element, (ForeignKeyConstraint, CheckConstraint)):
        return NOOP
    return compiler.visit_add_constraint(element, **kw)


@compiles(DropConstraint, "mysql")
def _drop_constraint(element, compiler, **kw):
    if isinstance(element.element, (ForeignKeyConstraint, CheckConstraint)):
        return NOOP
    return compiler.visit_drop_constraint(element, **kw)


@compiles(PrimaryKeyConstraint, "mysql")
def _primary_key(element, compiler, **kw):
    table = element.table
    if table is not None and len(element.columns) and not plan_for(table).keep_pk:
        cols = ", ".join(compiler.preparer.quote(c.name) for c in element.columns)
        return f"KEY {compiler.preparer.quote(element.name or table.name + '_id')} ({cols})"
    return compiler.visit_primary_key_constraint(element, **kw)


@compiles(UniqueConstraint, "mysql")
def _unique_constraint(element, compiler, **kw):
    table = element.table
    cols = tuple(c.name for c in element.columns)
    if table is not None and cols and not plan_for(table).enforces(cols):
        name = element.name or f"{table.name}_{'_'.join(cols)}_idx"
        return f"KEY {compiler.preparer.quote(name)} ({', '.join(compiler.preparer.quote(c) for c in cols)})"
    return compiler.visit_unique_constraint(element, **kw)


@compiles(CreateIndex, "mysql")
def _create_index(element, compiler, **kw):
    index = element.element
    if index.unique:                      # already part of CREATE TABLE (or an expression index, see below)
        return NOOP
    if _index_columns(index) is None:     # no indexes on expressions
        return NOOP
    return compiler.visit_create_index(element, **kw)


@compiles(CreateTable, "mysql")
def _create_table(element, compiler, **kw):
    table = element.element
    plan = plan_for(table)
    text = compiler.visit_create_table(element, **kw)
    q = compiler.preparer.quote
    extra = []
    for index in sorted(table.indexes, key=lambda i: i.name or ""):
        if index.unique and (cols := _index_columns(index)):
            kind = "UNIQUE KEY" if plan.enforces(cols) else "KEY"
            extra.append(f"{kind} {q(index.name)} ({', '.join(q(c) for c in cols)})")
    if plan.shard:
        extra.append(f"SHARD KEY ({', '.join(q(c) for c in plan.shard)})")
    head, sep, tail = text.rpartition("\n)")
    if extra:
        head += "".join(f", \n\t{line}" for line in extra)
    kind = "CREATE ROWSTORE REFERENCE TABLE" if TABLES == "reference" else "CREATE ROWSTORE TABLE"
    text = (head + sep + tail).replace("CREATE TABLE", kind, 1)
    text = _UNHEX_DEFAULT.sub(lambda m: f"DEFAULT 0x{m.group(1)}", text)
    log.info("SingleStore: %s as %s", table.name, plan)
    return text


# --- statements ------------------------------------------------------------------------------------------------------
# SQL that Airflow writes for MySQL and that SingleStore refuses, rewritten when SQLAlchemy compiles the statement:
#   DELETE ... USING                      -> DELETE <table> FROM ...
#   (a, b) IN (SELECT ...)                -> EXISTS (SELECT 1 FROM (...) WHERE ...)
#   RELEASE SAVEPOINT                     -> nothing (there are no savepoints)
#   SELECT <join> ... FOR UPDATE          -> the same SELECT without the row lock
#   EXISTS (<row's region in dynamic_region>) -> "the row has a region"


_DELETE_USING = re.compile(r"^(\s*)DELETE FROM (\S+) USING ")


@compiles(Delete, "mysql")
def _delete(element, compiler, **kw):
    """`DELETE FROM a USING a, b WHERE ...` (MySQL) is `DELETE a FROM a, b WHERE ...` here."""
    return _DELETE_USING.sub(r"\1DELETE \2 FROM ", compiler.visit_delete(element, **kw), count=1)


def _as_select(element):
    """The SELECT behind the right-hand side of IN (it comes wrapped as a scalar subquery or a grouping)."""
    seen = 0
    while not isinstance(element, SelectBase) and hasattr(element, "element") and seen < 5:
        element, seen = element.element, seen + 1
    return element if isinstance(element, SelectBase) else None


@compiles(BinaryExpression, "mysql")
def _binary(element, compiler, **kw):
    """`(a, b) IN (SELECT x, y ...)` is not supported: it becomes `EXISTS (SELECT 1 FROM (...) t WHERE t.x = a AND t.y = b)`."""
    if element.operator in (operators.in_op, operators.not_in_op) and isinstance(element.left, Tuple):
        inner = _as_select(element.right)
        if inner is not None:
            sub = inner.subquery()
            pairs = list(zip(sub.c, element.left.clauses))
            found = exists(select(literal_column("1")).select_from(sub).where(and_(*[c == v for c, v in pairs])))
            return compiler.process(~found if element.operator is operators.not_in_op else found, **kw)
    return compiler.visit_binary(element, **kw)


@compiles(ReleaseSavepointClause, "mysql")
def _release_savepoint(element, compiler, **kw):
    """SingleStore has no savepoints. It accepts SAVEPOINT and ROLLBACK TO SAVEPOINT and does nothing, but refuses
    RELEASE SAVEPOINT ("does not exist"). So a nested transaction (`session.begin_nested()`) is not rolled back on
    its own: what it wrote stays in the surrounding transaction. A refused statement itself never leaves anything."""
    return NOOP


_for_update_clause = MySQLCompiler.for_update_clause


def _for_update_without_joins(self, select, **kw):
    """`SELECT ... FOR UPDATE` works on one table only ("Distributed joins running with FOR UPDATE" is refused), so a
    SELECT that joins is sent without the row lock. Airflow then reads and updates without holding the rows; with one
    scheduler and one API server per environment nothing else competes for them."""
    froms = select.get_final_froms()
    if len(froms) != 1 or isinstance(froms[0], Join):
        return ""
    return _for_update_clause(self, select, **kw)


MySQLCompiler.for_update_clause = _for_update_without_joins


REGION_TABLE = "dynamic_region"
NO_REGION = UUID(int=0)      # airflow.models.dynamic_region.SENTINEL_REGION_ID: the region_id of a row without region


def _region_owner(element):
    """For `EXISTS (SELECT dynamic_region.id FROM dynamic_region WHERE dynamic_region.id = <other table>.region_id
    AND ...)`: that other column. None for every other EXISTS (also one that looks from dynamic_region at another
    table)."""
    def table_name(column):
        return getattr(getattr(column, "table", None), "name", None)

    inner = _as_select(element.element)
    if inner is None or getattr(inner, "whereclause", None) is None:
        return None
    # what the subquery selects tells which table it reads; the row's own table only drops out of FROM at compile time
    if {table_name(c) for c in inner.selected_columns} != {REGION_TABLE}:
        return None
    for node in visitors.iterate(inner.whereclause):
        if isinstance(node, BinaryExpression) and node.operator is operators.eq:
            for mine, other in ((node.left, node.right), (node.right, node.left)):
                if table_name(mine) == REGION_TABLE and getattr(mine, "name", None) == "id":
                    if table_name(other) not in (None, REGION_TABLE):
                        return other
    return None


@compiles(Exists, "mysql")
def _exists(element, compiler, **kw):
    """Airflow asks "does this row's region exist (as the task's own expansion / at the top level / in this pass)?"
    with a subquery on dynamic_region that depends on the row. SingleStore refuses such a subquery in ORDER BY, inside
    another scalar subquery, and, for sharded tables, wherever the tables are sharded differently. It becomes "this
    row has a region". That is the same answer for a task expanded with `.expand()`; for a task inside a mapped task
    group or a loop it is not, so those two features are not supported on this database."""
    owner = _region_owner(element)
    if owner is not None:
        return compiler.process(owner != literal(NO_REGION, owner.type), **kw)
    return compiler.visit_unary(element, **kw)
