"""Create the configured local parity database if PostgreSQL does not have it."""

from __future__ import annotations

import argparse
from pathlib import Path
import sys

from scripts.parity_store.connection import DEFAULT_ENV_FILE, database_dsn, load_env_file


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=n/a
def ensure_database(dsn: str) -> bool:
    """Create one missing database without changing any existing database."""

    try:
        import psycopg
        from psycopg import sql
        from psycopg.conninfo import conninfo_to_dict, make_conninfo
    except ModuleNotFoundError as exc:
        raise RuntimeError("install requirements-parity-store.txt first") from exc

    parameters = conninfo_to_dict(dsn)
    database_name = parameters.get("dbname")
    if not database_name:
        raise ValueError("the parity PostgreSQL connection must specify a database")
    maintenance_parameters = dict(parameters)
    maintenance_parameters["dbname"] = "postgres"
    maintenance_dsn = make_conninfo(**maintenance_parameters)
    with psycopg.connect(maintenance_dsn, autocommit=True) as connection:
        exists = connection.execute(
            "SELECT 1 FROM pg_database WHERE datname = %s", (database_name,)
        ).fetchone()
        if exists:
            return False
        connection.execute(
            sql.SQL("CREATE DATABASE {}").format(sql.Identifier(database_name))
        )
    return True


# VERIFY: source=reviewed@2026-12-15; parity=pending; benchmark=n/a
def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--env-file", type=Path, default=DEFAULT_ENV_FILE)
    args = parser.parse_args(argv)
    load_env_file(args.env_file)
    created = ensure_database(database_dsn())
    print("Parity database created." if created else "Parity database already exists.")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError, ValueError) as exc:
        print(str(exc), file=sys.stderr)
        raise SystemExit(2) from exc
