"""Shared catalog view for desktop and CLI, independent of the renderer."""

from collections import Counter, defaultdict
from pathlib import Path

from local_project_manager.catalog import KINDS, io_path
from local_project_manager.daily import purpose_excerpt, purpose_matches, purpose_words


KINDS_GROUPED = (*KINDS, "package", "tool", "archive", "resource")
PAGE_SIZE = 60


def presentation(item):
    return {key: value for key, value in item.items()
            if key not in ("launchers", "members", "records", "purpose_evidence")}


class Library:
    def __init__(self, inventory, daily):
        self.inventory = inventory
        self.daily = daily

    def items(self, *, details=False, purpose_evidence=False):
        return self.daily.enrich(self.inventory.list(), details=details, purpose_evidence=purpose_evidence)

    @staticmethod
    def matching(items, *, query="", kind=None, location=None, favorites=False, missing=False, cleanup=False):
        words = purpose_words(query)
        for item in items:
            paths = [item["path"], *(place["path"] for place in item["locations"])]
            if (kind and item["kind"] != kind) or (favorites and not item["favorite"]):
                continue
            if cleanup and "待清理" not in (*item["tags"], *item.get("member_tags", ())):
                continue
            if location and not any(Path(location) == Path(Path(path).anchor) for path in paths):
                continue
            if missing and any(io_path(path).exists() for path in paths):
                continue
            text = " ".join((item["name"], item["notes"], *paths, *item["tags"],
                             *item.get("search_terms", ()), *item["purpose_terms"]))
            if purpose_matches(words, text):
                yield item

    @staticmethod
    def chain(item, by_key):
        """The nearest parent comes first. Stop at a missing or cyclic link."""
        seen = {item["key"]}
        parent = item["parent"]
        while parent in by_key and parent not in seen:
            seen.add(parent)
            yield by_key[parent]
            parent = by_key[parent]["parent"]

    def detail(self, key):
        items = self.items(details=key)
        by_key = {item["key"]: item for item in items}
        item = by_key.get(key)
        if not item:
            raise ValueError("找不到这条软件或项目记录。")
        def summary(row):
            return {field: row[field] for field in ("key", "id", "name", "kind", "path")}
        result = dict(item, ancestors=[summary(parent) for parent in reversed(list(self.chain(item, by_key)))],
                      children=[summary(child) for child in items if child["parent"] == key])
        result["purpose_evidence"] = [dict(source, text=source["text"][:720]) for source in item["purpose_evidence"]]
        return result

    def query(self, *, page=1, page_size=PAGE_SIZE, expanded=(), **filters):
        if type(page) is not int or page < 1 or type(page_size) is not int or not 1 <= page_size <= 200:
            raise ValueError("页码须为正整数，每页须为 1 到 200 项。")
        expanded = set(expanded)
        items = self.items(purpose_evidence=True)
        by_key = {item["key"]: item for item in items}
        matched = {item["key"] for item in self.matching(items, **filters)}
        parents = {item["key"]: list(self.chain(item, by_key)) for item in items}
        roots = {item["key"]: (parents[item["key"]][-1]["key"] if parents[item["key"]] else item["key"])
                 for item in items}
        main = set(roots.values())
        matched_main = {roots[key] for key in matched}
        filtered = any(value.strip() if isinstance(value, str) else value for value in filters.values())
        visible = set()
        for item in items:
            key = item["key"]
            if key in matched and (filtered or item["pinned"] or all(
                    parent["key"] in expanded for parent in parents[key])):
                visible.add(key)
                visible.update(parent["key"] for parent in parents[key])

        children = defaultdict(list)
        for item in items:
            key = item["key"]
            if key in visible:
                parent = item["parent"]
                children[parent if parent in visible else None].append(key)
        ordered = []
        seen = set()
        for key in [*children[None], *(item["key"] for item in items if item["key"] in visible)]:
            pending = [key]
            while pending:
                current = pending.pop()
                if current in seen:
                    continue
                seen.add(current)
                ordered.append(current)
                pending.extend(reversed(children[current]))
        pages = max(1, (len(ordered) + page_size - 1) // page_size)
        page = min(page, pages)
        child_count = Counter(item["parent"] for item in items)
        rows = []
        words = purpose_words(filters.get("query", ""))
        for key in ordered[(page - 1) * page_size: page * page_size]:
            item = by_key[key]
            hits = []
            if words and key in matched:
                for source in item["purpose_evidence"]:
                    if excerpt := purpose_excerpt(source["text"], words):
                        hits.append(dict(source, text=excerpt))
                    if len(hits) == 3:
                        break
            rows.append(dict(presentation(item), context=key not in matched, mainKey=roots[key],
                             depth=len(parents[key]), childCount=child_count[key],
                             parentName=parents[key][0]["name"] if parents[key] else "",
                             purpose=next(iter(item["purpose_terms"]), "")[:160], purpose_hits=hits))

        def counts(keys):
            return {"main": len({roots[key] for key in keys}),
                    "children": sum(roots[key] != key for key in keys),
                    "groupedRows": len(keys),
                    "records": len({record["id"] for key in keys for record in (by_key[key], *by_key[key]["records"])})}

        drives = sorted({Path(path).anchor for item in items
                         for path in (item["path"], *(place["path"] for place in item["locations"]))
                         if Path(path).anchor})
        return {"rows": rows, "rowCount": len(ordered), "page": page, "pages": pages,
                "mainKeys": [item["key"] for item in items if item["key"] in matched_main],
                "counts": counts(matched), "totals": counts(by_key), "drives": drives,
                "byKind": dict(Counter(by_key[key]["kind"] for key in main))}
