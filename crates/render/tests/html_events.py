"""Prints what Python's own HTML parser finds in HTML documents, for the tests of render.

Standard input: documents in UTF-8, each followed by a NUL byte, which no document may contain.
Standard output: one JSON array of strings for each document, one string for each event.
"""

import json
import sys
from html.parser import HTMLParser


class Events(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.events = []
        self.text = []

    def add(self, event):
        if self.text:
            self.events.append("text " + "".join(self.text))
            self.text = []
        if event is not None:
            self.events.append(event)

    def handle_starttag(self, tag, attrs):
        parts = [name if value is None else f"{name}={value}" for name, value in attrs]
        self.add(" | ".join(["start " + tag, *parts]))

    def handle_startendtag(self, tag, attrs):
        self.add("self-closing " + tag)

    def handle_endtag(self, tag):
        self.add("end " + tag)

    def handle_data(self, data):
        self.text.append(data)

    def handle_decl(self, decl):
        self.add("declaration " + decl)

    def handle_comment(self, data):
        self.add("comment " + data)

    def handle_pi(self, data):
        self.add("instruction " + data)

    def unknown_decl(self, data):
        self.add("unknown declaration " + data)


documents = sys.stdin.buffer.read().split(b"\0")
if documents.pop() != b"":
    sys.exit("the last document has no NUL byte after it")
for document in documents:
    parser = Events()
    parser.feed(document.decode("utf-8", errors="strict"))
    parser.close()
    parser.add(None)
    print(json.dumps(parser.events))
