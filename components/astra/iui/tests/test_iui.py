import sqlite3
import unittest

from astra_iui import DEFINITION, IuiStore, expression, web_assets


class Cards(unittest.TestCase):
    def setUp(self):
        db = sqlite3.connect(":memory:")
        self.addCleanup(db.close)
        self.store = IuiStore(db)
        self.store.create_session("first")
        self.store.create_session("second")

    def create(self, **overrides):
        return self.store.render("first", {
            "title": "Review",
            "purpose": "question",
            "blocks": [{"id": "tasks", "type": "checklist",
                        "items": [{"id": "one", "label": "Read"}]}],
            **overrides,
        }, operation="test")["iui_id"]

    def test_revisions_and_session_ownership(self):
        key = self.create()
        loaded = self.store.get("first", key)
        self.assertEqual(loaded["state"], {"$reply": "", "tasks/one": False})
        changed, conflict = self.store.update("first", key, 0, {"tasks/one": True})
        self.assertIsNone(conflict)
        self.assertEqual(changed["revision"], 1)
        self.assertEqual(self.store.update("first", key, 0, {})[1], changed)
        self.assertEqual(self.store.answer("first", key, 1)[0]["purpose"], "question")
        with self.assertRaises(ValueError):
            self.store.update("second", key, 1, {"tasks/one": False})
        with self.assertRaises(ValueError):
            self.store.render("second", loaded["document"], operation="test")
        self.assertEqual(self.store.get("first", key), changed)
        self.store.delete_session("first")
        with self.assertRaises(ValueError):
            self.store.get("first", key)

    def test_confirmations_require_explicit_answer(self):
        key = self.create(purpose="confirmation")
        with self.assertRaises(ValueError):
            self.store.answer("first", key, 0)
        self.store.update("first", key, 0, {"$decision": "cancel"})
        self.assertIn("取消", self.store.answer("first", key, 1)[0]["content"])

    def test_math_and_assets(self):
        self.assertEqual(expression("total / daily", {"total", "daily"}, {"total": 24, "daily": 2}), 12)
        with self.assertRaises(ValueError):
            expression("obj.method()", {"obj"})
        with self.assertRaises(ValueError):
            expression("2 ** 500", set(), {})
        self.assertEqual(DEFINITION["function"]["name"], "render_iui")
        for name in ("iui.mjs", "iui.css"):
            self.assertTrue(web_assets().joinpath(name).is_file())


if __name__ == "__main__":
    unittest.main()
