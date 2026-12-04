---
name: docs_sync
description: Maintain one canonical source for introduction and help text and synchronize local copies.
---

Locate the workspace's canonical introduction, help and version notes. In the original Zhufeng project these were README.md, docs/使用帮助.md and the version notes. Determine the equivalents from the current project. Edit the canonical Markdown first, trace which local pages read it and update any generated or manually maintained copies within the requested scope. Preserve the existing page layouts, then check the displayed content or the resulting diff.

Treat publishing, remote synchronization and account access as separate actions that require the user's authorization. Do not read private credentials or embed secrets in commands or documentation.
