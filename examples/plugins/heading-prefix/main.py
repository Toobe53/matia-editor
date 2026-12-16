# SPDX-License-Identifier: Apache-2.0
# Copyright 2026 The Matia Authors
"""Prefix the first heading of the example document; repeating is a no-op."""


def prefix_heading(doc):
    heading = doc.get("h-0001")
    if heading and heading["kind"] == "Heading" and not heading["text"].startswith("§ "):
        doc.update(heading["id"], "§ " + heading["text"])
