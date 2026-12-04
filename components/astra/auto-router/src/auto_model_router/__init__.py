"""Offline model selection extracted from AstraAgent's auto_router.py."""
from dataclasses import dataclass
from math import inf, isfinite
import re

TIERS = ("standard", "advanced", "flagship")


def analyze(body):
    text = str(body.get("content", ""))
    coding = bool(
        re.search(r"代码|编程|审阅|审查|调试|架构|bug|code|debug|refactor", text, re.I)
    )
    complex_task = bool(
        re.search(
            r"全面|复杂|深入|系统设计|证明|科研|architecture|comprehensive", text, re.I
        )
    )
    image = bool(
        re.search(
            r"生图|生成.{0,5}图|画一|绘制|参考图|改成.{0,10}风格|generate.{0,10}image",
            text,
            re.I,
        )
    )
    tier = (
        "flagship"
        if complex_task
        else "advanced" if coding or len(text) > 4000 else "standard"
    )
    return {
        "task_type": (
            "image_editing"
            if image and body.get("attachments")
            else (
                "image_generation"
                if image
                else "coding" if coding else "reasoning" if complex_task else "chat"
            )
        ),
        "recommended_tier": tier,
        "reasoning_effort": "high" if complex_task else "medium" if coding else "low",
    }


@dataclass(frozen=True)
class Model:
    id: str
    provider: str
    context_window: int
    tier: str = "advanced"
    input_price: float | None = None
    output_price: float | None = None
    currency: str = "USD"
    multimodal: bool = False
    tool_calling: bool = False
    enabled: bool = True
    kind: str = "chat"
    reasoning: tuple[str, ...] = ("low", "medium", "high")

    def __post_init__(self):
        if not self.id or not self.provider or self.tier not in TIERS:
            raise ValueError("Model ID, provider and a known tier are required")
        if type(self.context_window) is not int or self.context_window < 0:
            raise ValueError("Context window must be a nonnegative integer")
        for price in (self.input_price, self.output_price):
            if price is not None and (type(price) not in (int, float) or price < 0
                                      or price > 10**12 or not isfinite(price)):
                raise ValueError("Price must be finite and nonnegative")
        if len(set(self.reasoning)) != len(self.reasoning) or any(
            effort not in ("low", "medium", "high", "xhigh", "max") for effort in self.reasoning
        ):
            raise ValueError("Invalid reasoning efforts")


@dataclass(frozen=True)
class Diagnostic:
    model: Model
    reason: str

    @property
    def eligible(self):
        return not self.reason


@dataclass(frozen=True)
class Route:
    model: Model | None
    diagnostics: tuple[Diagnostic, ...]
    task_type: str
    recommended_tier: str
    reasoning: str | None
    reason: str


def route(models, prompt, *, tokens=None, vision=False, tools=False, provider=None,
          model_id=None, minimum_tier="standard", strategy="balanced", currency="USD",
          recommended_tier=None):
    """Return a route and offline diagnostics without dispatching a request."""
    if minimum_tier not in TIERS or strategy not in ("balanced", "quality", "price"):
        raise ValueError("Unknown strategy or minimum tier")
    if recommended_tier is not None and recommended_tier not in TIERS:
        raise ValueError("Unknown recommended tier")
    if not isinstance(prompt, str):
        raise TypeError("prompt must be a string")
    judgment = analyze({"content": prompt, "attachments": vision})
    target = recommended_tier or judgment["recommended_tier"]
    if tokens is None:
        tokens = (len(prompt.encode("utf-8")) + 2) // 3 + (1024 if vision else 0)
    if type(tokens) is not int or tokens < 0:
        raise ValueError("tokens must be a nonnegative integer")

    def issue(model):
        if provider is not None and model.provider != provider:
            return "outside provider scope"
        if model_id is not None and model.id != model_id:
            return "not the explicitly selected model"
        if model.enabled is False:
            return "disabled"
        if model.kind not in ("auto", "chat"):
            return "not a chat model"
        if not model.context_window:
            return "missing context specification"
        if 4 * (model.context_window - 1024) < 5 * tokens:
            return "insufficient context"
        if vision and model.multimodal is not True:
            return "vision unconfirmed"
        if tools and model.tool_calling is not True:
            return "tool calling unconfirmed"
        if model_id is None and TIERS.index(model.tier) < TIERS.index(minimum_tier):
            return "below minimum tier"
        return ""

    diagnostics = tuple(Diagnostic(model, issue(model)) for model in models)
    available = [row.model for row in diagnostics if row.eligible]
    if not available:
        return Route(None, diagnostics, judgment["task_type"], target, None, "no eligible model")
    preferred = [model for model in available if TIERS.index(model.tier) >= TIERS.index(target)]
    pool = (preferred or available) if model_id is None else available

    def price(model):
        if model.currency != currency or model.input_price is None or model.output_price is None:
            return inf
        return model.input_price + model.output_price

    def rank(model):
        tier = TIERS.index(model.tier)
        order = (price(model), tier) if strategy == "price" else ((-tier if strategy == "quality" else tier), price(model))
        return (*order, model.id, model.provider)

    chosen = min(pool, key=rank)
    effort = judgment["reasoning_effort"]
    efforts = ("low", "medium", "high", "xhigh", "max")
    supported = sorted(chosen.reasoning, key=lambda value: abs(efforts.index(value) - efforts.index(effort)))
    reason = "explicit model" if model_id is not None else strategy if preferred else "fallback below recommendation"
    if strategy == "price" and price(chosen) == inf:
        reason += "; missing comparable price"
    return Route(chosen, diagnostics, judgment["task_type"], target, supported[0] if supported else None, reason)
