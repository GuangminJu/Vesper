"""Read a configurator JSON catalog and print an offline selection."""
import argparse
from dataclasses import asdict
import json
from pathlib import Path

from . import Model, TIERS, route


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalog", type=Path)
    parser.add_argument("prompt")
    parser.add_argument("--tokens", type=int)
    parser.add_argument("--vision", action="store_true")
    parser.add_argument("--tools", action="store_true")
    parser.add_argument("--provider")
    parser.add_argument("--model-id")
    parser.add_argument("--minimum-tier", choices=TIERS, default="standard")
    parser.add_argument("--strategy", choices=("balanced", "quality", "price"), default="balanced")
    options = vars(parser.parse_args())
    catalog = options.pop("catalog")
    try:
        if catalog.stat().st_size > 4 * 1024 * 1024:
            raise ValueError("Catalog exceeds 4 MiB")
        data = json.loads(catalog.read_text(encoding="utf-8-sig"))
        if not isinstance(data, list):
            raise ValueError("Catalog must be an array")
        decision = route([Model(**row) for row in data], **options)
    except (OSError, ValueError, TypeError) as error:
        parser.error(str(error))
    print(json.dumps(asdict(decision), ensure_ascii=False, indent=2))
    return 0 if decision.model else 2


if __name__ == "__main__":
    raise SystemExit(main())
