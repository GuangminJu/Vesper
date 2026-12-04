import unittest

from auto_model_router import Model, route


class Routing(unittest.TestCase):
    def setUp(self):
        self.small = Model("small", "a", 4096, "standard", 1, 2)
        self.large = Model("large", "a", 32768, "flagship", 4, 8, multimodal=True,
                           tool_calling=True, reasoning=("low", "high"))
        self.other = Model("other", "b", 32768, "advanced", 0, 0, "EUR")
        self.models = [self.small, self.large, self.other]

    def test_strategies(self):
        self.assertEqual(route(self.models, "hello").model, self.small)
        self.assertEqual(route(self.models, "hello", strategy="quality").model, self.large)
        self.assertEqual(route(self.models, "hello", strategy="price", currency="EUR").model, self.other)
        result = route(self.models, "comprehensive architecture")
        self.assertEqual(result.model, self.large)
        self.assertEqual(result.reasoning, "high")

    def test_requirement_diagnostics(self):
        result = route(self.models, "normal", tokens=512, vision=True, tools=True, provider="a")
        self.assertEqual(result.model, self.large)
        self.assertEqual(result.diagnostics[0].reason, "vision unconfirmed")
        self.assertEqual(result.diagnostics[2].reason, "outside provider scope")
        result = route(self.models, "normal", tokens=50_000)
        self.assertIsNone(result.model)
        self.assertTrue(all(row.reason == "insufficient context" for row in result.diagnostics))

    def test_explicit_selection_and_fallback(self):
        result = route(self.models, "use model: large", model_id="small", minimum_tier="flagship")
        self.assertEqual(result.model, self.small)
        result = route([self.small], "architecture")
        self.assertEqual(result.reason, "fallback below recommendation")
        self.assertIsNone(route([self.small], "test", model_id="small", tools=True).model)
        self.assertIsNone(route([self.small], "test", minimum_tier="advanced").model)

    def test_metadata_and_invalid_inputs(self):
        with self.assertRaises(ValueError):
            Model("broken", "a", 4096, input_price=float("nan"))
        with self.assertRaises(ValueError):
            route(self.models, "test", tokens=-1)
        unconfirmed = Model("off", "a", 4096, enabled=False)
        nonchat = Model("image", "a", 4096, kind="image")
        result = route([unconfirmed, nonchat], "test")
        self.assertEqual([row.reason for row in result.diagnostics], ["disabled", "not a chat model"])


if __name__ == "__main__":
    unittest.main()
