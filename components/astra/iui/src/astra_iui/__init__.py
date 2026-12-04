"""Host-independent Intelligent UI engine and session-owned SQLite store."""
from importlib.resources import files
import sqlite3
from uuid import uuid4

from . import engine
from .engine import DEFINITION, MODEL_INSTRUCTIONS, expression, validate

__all__ = ['DEFINITION', 'MODEL_INSTRUCTIONS', 'IuiStore', 'expression', 'validate', 'web_assets']


def web_assets():
    """Locate the bundled browser ES module and CSS."""
    return files('astra_iui').joinpath('web')


class IuiStore:
    """Use a dedicated, idle sqlite3 connection in its creating thread."""

    def __init__(self, db):
        if db.in_transaction or db.isolation_level is None or getattr(db, 'autocommit', None) is True:
            raise ValueError('Use an idle dedicated SQLite connection with default transaction settings')
        db.row_factory = sqlite3.Row
        db.execute('PRAGMA foreign_keys=ON')
        if not db.execute('PRAGMA foreign_keys').fetchone()[0]:
            raise ValueError('SQLite foreign keys must be enabled')
        self.db = db
        with db:
            db.execute('CREATE TABLE IF NOT EXISTS sessions(id TEXT PRIMARY KEY)')
            engine.initialize(db)

    def create_session(self, session):
        if not isinstance(session, str) or not session.strip():
            raise ValueError('A nonempty session ID is required')
        with self.db:
            self.db.execute('INSERT OR IGNORE INTO sessions(id) VALUES(?)', (session,))

    def delete_session(self, session):
        with self.db:
            self.db.execute('DELETE FROM sessions WHERE id=?', (session,))

    def render(self, session, document, operation=None):
        with self.db:
            return engine.render(self.db, session, document, operation or uuid4().hex)

    def get(self, session, card_id):
        return engine.get(self.db, card_id, session)

    def update(self, session, card_id, revision, patch):
        with self.db:
            return engine.update(self.db, card_id, session, revision, patch)

    def answer(self, session, card_id, revision):
        return engine.answer(self.db, card_id, session, revision)
