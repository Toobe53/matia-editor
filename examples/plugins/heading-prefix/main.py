# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
"""Prefix the first heading of the example document; repeating is a no-op."""


def prefix_heading(doc):
    headings = doc.select(kind="Heading", limit=1)
    if not headings:
        return
    heading = headings[0]
    if not heading["text"].startswith("§ "):
        doc.update(heading["id"], "§ " + heading["text"])
