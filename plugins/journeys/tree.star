# The tree of an app's journeys: by entry, then by the shared steps records
# they use, then by step headings two or more of them share
# (plugins/journeys/README.md, The tree).

RANK = {"entry": 0, "steps": 0, "step": 1, "journey": 2}

def _node(kind, name, path = None, title = None):
    return {"kind": kind, "name": name, "path": path, "title": title, "kids": {}, "order": []}

def _child(node, key, fresh):
    if key not in node["kids"]:
        node["kids"][key] = fresh
        node["order"].append(key)
    return node["kids"][key]

def _stem(path):
    name = path.rpartition("/")[2]
    return name[:-3] if name.endswith(".md") else name

def build(app, journeys, titles):
    """The tree's entry nodes.

    `journeys` holds `(path, record, parsed, last)` for each journey;
    `titles` maps a steps record's path to its title. A steps record a
    journey uses is always a branch. A run of step headings that only one
    journey has is dropped, so the journey sits under the last shared node.
    """
    root = _node("app", app)
    bound = 2
    for path, record, parsed, last in journeys:
        entry = record.get("entry") or "(no entry)"
        node = _child(root, ("entry", entry), _node("entry", entry))
        last_use = None
        for step in parsed["steps"]:
            if step["source"] != None:
                if step["use"] == last_use:
                    continue
                last_use = step["use"]
                node = _child(node, ("steps", step["source"]), _node("steps", _stem(step["source"]), step["source"], titles.get(step["source"])))
            else:
                last_use = None
                node = _child(node, ("step", step["id"]), _node("step", step["id"], None, step["title"]))
            bound += 1
        leaf = _node("journey", _stem(path), path, record.get("title"))
        leaf["journey"] = {"surface": record.get("surface"), "changes": record.get("changes"), "last": last}
        _child(node, ("journey", path), leaf)
        bound += 2

    # Every node, parents before children.
    order = [root]
    for i in range(bound + 1):
        if i >= len(order):
            break
        node = order[i]
        order.extend([node["kids"][key] for key in node["order"]])

    # Children before parents: count journeys, then drop single-journey heading runs.
    for node in reversed(order):
        if node["kind"] == "journey":
            node["count"] = 1
            node["out"] = []
            continue
        children = []
        count = 0
        lifted = False
        for key in node["order"]:
            kid = node["kids"][key]
            count += kid["count"]
            if kid["kind"] == "step" and kid["count"] == 1:
                children.extend(kid["out"])
                lifted = True
            else:
                children.append(_finished(kid))
        children = _merged(children, bound) if lifted else _sorted(children)
        node["count"] = count
        node["out"] = children
    entries = [_finished(node["kids"][key]) for key in root["order"]]
    return sorted(entries, key = lambda c: c["name"]), root["count"] if root["order"] else 0

def _sorted(children):
    return sorted(children, key = lambda c: (RANK[c["kind"]], c["name"]))

def _key(child):
    return (child["kind"], child["name"] if child["kind"] == "step" else child["path"])

def _merged(children, bound):
    """`children` with each node that shares its kind and path, or kind and
    name for a step, with an earlier sibling merged into it, at every depth.
    A node lifted from a single-journey heading run can meet such a sibling."""
    top = {"children": children}
    work = [top]
    for _ in range(bound + 1):
        if not work:
            break
        node = work.pop()
        out = []
        seen = {}
        grown = []
        for child in node["children"]:
            key = _key(child)
            if key in seen:
                held = seen[key]
                held["journeys"] += child["journeys"]
                held["children"] = held["children"] + child["children"]
                if held not in grown:
                    grown.append(held)
            else:
                seen[key] = dict(child)
                out.append(seen[key])
        node["children"] = _sorted(out)
        work.extend(grown)
    return top["children"]

def _finished(node):
    return {
        "kind": node["kind"],
        "name": node["name"],
        "path": node["path"],
        "title": node["title"],
        "journeys": node["count"],
        "journey": node.get("journey"),
        "children": node["out"],
    }

def groups_left_out(entries):
    """The entries without the root command and every command that has
    subcommands, as a crumbkit command list holds them."""
    return [e for e in entries if not [o for o in entries if o.startswith(e + " ")]]
