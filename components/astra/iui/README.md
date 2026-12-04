# AstraIUI

Extracted from [AstraAgent](https://github.com/xiaoycnj/AstraAgent/tree/c74966f83ed35275aace67c11abc48fbaea52b32); licensed under MIT. It renders model-produced documents as structured, session-owned chat cards rather than arbitrary web content.

The Python package provides the `render_iui` tool definition, validation, bounded arithmetic, and a versioned SQLite store. The browser module renders validated snapshots with native controls and text nodes. Supported blocks include text, metrics, cards, tables, charts, checklists, choices, quizzes and forms. No application server, provider SDK, or frontend framework is required.

## Python

```sh
python -m pip install .
```

```python
import sqlite3
from astra_iui import DEFINITION, IuiStore

with sqlite3.connect("cards.sqlite") as db:
    cards = IuiStore(db)
    cards.create_session("chat-1")
    result = cards.render("chat-1", {
        "title": "Plan",
        "blocks": [{"id": "tasks", "type": "checklist",
                    "items": [{"id": "review", "label": "Review the draft"}]}],
    })
    card_id = result["iui_id"]
    snapshot = cards.get("chat-1", card_id)
    updated, conflict = cards.update(
        "chat-1", card_id, snapshot["revision"], {"tasks/review": True}
    )
```

Use a dedicated SQLite connection with default transaction settings. Pass a stable, globally unique operation key when retrying the same model call. `update` returns `(snapshot, None)` on success, or `(None, current_snapshot)` on revision conflict. `answer` similarly returns a structured result or a conflict; it does not send a message. For confirmation cards, persist `$decision` from the user's explicit button action before calling `answer`.

## Browser renderer

Serve `web_assets().joinpath("iui.mjs")` and `iui.css` as static assets (or copy them from `src/astra_iui/web`). Load the stylesheet and call:

```js
import { mount } from './iui.mjs';

const view = mount(document.querySelector('#card'), validatedSnapshot, {
  onChange(patch) { /* queue a revision-checked save in your host */ },
  onSubmit(decision) { /* handle the explicit user response in your host */ },
  onDraft(text) { /* append text to a draft; do not auto-send */ },
});
// Call view.refresh(savedSnapshot, stillPendingChanges) after a save.
// Call view.setStatus(message) for save errors; remount for a new definition.
```

Only pass snapshots returned by the validator/store. The renderer has no network integration. Your host owns authorization, CSRF protection, rate and request-size limits, session IDs, and transport. A card's confirmation is a chat response, not permission to execute anything. SQLite files are not encrypted by this library; use your host's storage policy.

For a local example, run `python -m http.server --bind 127.0.0.1 8000` at the repository root and open `http://127.0.0.1:8000/examples/browser.html`.

## Tests

```sh
python -m pip install -e .
python -m unittest discover -s tests
node --check src/astra_iui/web/iui.mjs
```
