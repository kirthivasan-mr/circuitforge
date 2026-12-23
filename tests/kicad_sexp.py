"""Minimal KiCad s-expression reader shared by the routing suite tests."""
import re

TOKEN = re.compile(r'\(|\)|"(?:\\.|[^"\\])*"|[^\s()"]+')


def parse(text):
    stack, top = [], []
    for m in TOKEN.finditer(text):
        t = m.group()
        if t == "(":
            stack.append(top)
            top = []
        elif t == ")":
            node, top = top, stack.pop()
            top.append(node)
        else:
            top.append(t[1:-1] if t.startswith('"') else t)
    return top[0]


def kids(node, tag):
    return [k for k in node if isinstance(k, list) and k and k[0] == tag]


def field(node, tag, i=1, default=None):
    found = kids(node, tag)
    return found[0][i] if found and len(found[0]) > i else default
