# AutoModelRouter

A dependency-free Python extraction of the rules and ranking from [AstraAgent's auto_router.py](https://github.com/xiaoycnj/AstraAgent/blob/c74966f83ed35275aace67c11abc48fbaea52b32/auto_router.py). Released under CC0 1.0. The router returns a decision and one eligibility diagnostic per candidate; it does not call providers or execute tools.

```sh
python -m pip install .
```

```python
from auto_model_router import Model, route

models = [
    Model("small", "my-provider", 32_000, "standard", 0.2, 0.6),
    Model("large", "my-provider", 128_000, "flagship", 1.0, 3.0),
]
decision = route(models, "Help me write an outline", tokens=512, strategy="balanced")
print(decision.model.id if decision.model else decision.reason)
```

- Supply model metadata for each provider. No proprietary catalog or account settings are included.
- Filter by provider, model capability, context window, enabled state and minimum tier. An explicit `model_id` overrides tier preference but still must pass capability, context and provider checks.
- `balanced` prefers the lowest eligible tier from the recommended pool; `quality` prefers the highest; `price` ranks complete, same-currency prices first. All strategies fall back to eligible models if the recommended tier is unavailable. Price is the sum of input and output rates in matching units, not a billed-cost estimate.
- Supply `tokens` for the entire request when available. The default is a rough prompt-only estimate; vision adds a fixed estimate. A host may supply a trusted `recommended_tier` override. No judge API call is made, and prompt text is not allowed to select a provider or model explicitly.

```sh
python -m pip install -e .
python -m unittest discover -s tests
```
