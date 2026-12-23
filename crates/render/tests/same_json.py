"""Compares JSON texts in pairs with Python's own JSON parser, for the tests of render.

Standard input: an even number of texts in UTF-8, each followed by a NUL byte: a block as a reader of a page finds it,
and the arguments that were stored.
Standard output: for each pair a line, "same", or what is wrong with the block.
"""

import json
import sys

# ARCHITECTURE section 7.6; a line feed at the end is of the page.
HIDDEN = {
    *range(0x20), *range(0x7F, 0xA0), 0xAD, 0x61C, 0x180E, 0x200B, 0x200E, 0x200F, *range(0x2028, 0x202F),
    *range(0x2060, 0x2065), *range(0x2066, 0x206A), 0xFEFF, *range(0xFFF9, 0xFFFC), *range(0xE0000, 0xE0080),
}


def value(text):
    # Members in their order, also those with one name; numbers as they are written.
    return json.loads(text, object_pairs_hook=lambda pairs: ("object", pairs), parse_float=str, parse_int=str)


texts = [text.decode("utf-8", errors="strict") for text in sys.stdin.buffer.read().split(b"\0")]
if texts.pop() != "" or len(texts) % 2:
    sys.exit("the texts are not pairs that end with a NUL byte")
for block, stored in zip(texts[::2], texts[1::2]):
    block = block.strip("\n")
    try:
        problem = "same" if value(block) == value(stored) else "another value"
    except ValueError as error:
        problem = f"not JSON: {ascii(str(error))}"
    if any(ord(character) in HIDDEN for character in block):
        problem = "a hidden character"
    print(problem)
