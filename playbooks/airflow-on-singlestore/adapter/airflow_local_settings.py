"""Airflow imports this module when it starts (it looks for `airflow_local_settings` in $AIRFLOW_HOME/config).

The metadata database of the workshop's Airflows is SingleStore, which needs other tables and a few other statements
than MySQL: `singlestore_backend.py` holds them. `AIRFLOW_SINGLESTORE_TABLES` picks how the tables are made
(`sharded`, the default, or `reference`); `off` leaves Airflow as it is, for a real MySQL database.
"""
import os

if os.environ.get("AIRFLOW_SINGLESTORE_TABLES", "sharded").strip().lower() != "off":
    import singlestore_backend  # noqa: F401  (registers its rules with SQLAlchemy)
