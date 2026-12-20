# WEEP's plugin for pytest, passed to the user's run as `-p weep_pytest`
# with its folder first on PYTHONPATH. It writes WEEP's test protocol
# (weep_protocol) beside pytest's own terminal output, which it leaves as
# it is. WEEP's own, written from pytest's public hooks (`pytest_*`), its
# reports and its node ids.

import os

import pytest

from weep_protocol import place_in, send, shown, unittest_sides

# Where each collected test is: node id -> (file, path, line).
_known = {}
# What a test running now has gathered: node id -> its record so far.
_running = {}
# The file whose tests are running, and when it started.
_current = [None]
# The two sides of the last `==` pytest's assertion rewriting explained.
_compared = [None]


def _root(config):
    root = getattr(config, "rootpath", None)
    if root is None:
        root = config.rootdir
    return str(root)


def _parts(nodeid):
    """The node id's names after its file (`Class`, `test[params]`), split
    at `::` outside a parametrized id's brackets."""
    at = nodeid.find("::")
    if at < 0:
        return [nodeid]
    rest = nodeid[at + 2 :]
    parts, depth, word, i = [], 0, "", 0
    while i < len(rest):
        c = rest[i]
        if c == "[":
            depth += 1
        elif c == "]" and depth:
            depth -= 1
        if depth == 0 and rest.startswith("::", i):
            parts.append(word)
            word, i = "", i + 2
            continue
        word += c
        i += 1
    parts.append(word)
    return parts


def _file_of_item(item):
    path = getattr(item, "path", None)
    if path is None:
        path = item.fspath
    return os.path.abspath(str(path))


def _where(nodeid, location, config):
    if nodeid in _known:
        return _known[nodeid]
    file = os.path.abspath(os.path.join(_root(config), (location or ("",))[0] or nodeid.split("::")[0]))
    line = location[1] + 1 if location and location[1] is not None else None
    return file, _parts(nodeid), line


_config = [None]


def pytest_configure(config):
    _config[0] = config


def pytest_sessionstart(session):
    send(
        {
            "e": "run",
            "runner": "pytest",
            "version": getattr(pytest, "__version__", ""),
            "root": _root(session.config),
        }
    )


def _last_error_line(text):
    """What a report without a crash (a file that could not be collected)
    says last in pytest's `E` lines: the exception; else its last line."""
    lines = [line for line in text.splitlines() if line.strip()]
    errors = [line[1:].strip() for line in lines if line.startswith("E ")]
    if errors:
        return errors[-1]
    return lines[-1].strip() if lines else ""


def _error(longrepr, message=None, file=None, line=None, sides=None, hook=None):
    text = str(longrepr) if longrepr is not None else ""
    if message is None:
        crash = getattr(longrepr, "reprcrash", None)
        message = getattr(crash, "message", None) or _last_error_line(text)
    error = {"message": message, "stack": text}
    if file is not None and line is not None:
        error["file"] = file
        error["line"] = line
    if sides is not None:
        expected, actual = sides
        error["expected"] = shown(expected)
        error["actual"] = shown(actual)
    if hook:
        error["hook"] = hook
    return error


def pytest_collectreport(report):
    if not report.failed:
        return
    config = _config[0]
    name = report.nodeid.split("::")[0]
    file = os.path.abspath(os.path.join(_root(config), name)) if config else name
    send({"e": "file-end", "file": file, "errors": [_error(report.longrepr)]})


def pytest_collection_finish(session):
    files = {}
    for item in session.items:
        file = _file_of_item(item)
        location = getattr(item, "location", None)
        line = location[1] + 1 if location and location[1] is not None else None
        _known[item.nodeid] = (file, _parts(item.nodeid), line)
        files.setdefault(file, []).append(item.nodeid)
    for file, ids in files.items():
        send({"e": "file", "file": file, "count": len(ids)})
        for nodeid in ids:
            _, path, line = _known[nodeid]
            record = {"e": "found", "file": file, "path": path}
            if line is not None:
                record["line"] = line
            send(record)


def _end_file():
    if _current[0] is not None:
        send({"e": "file-end", "file": _current[0], "errors": []})
        _current[0] = None


def pytest_runtest_logstart(nodeid, location):
    _compared[0] = None
    file, path, line = _where(nodeid, location, _config[0])
    if _current[0] != file:
        _end_file()
        _current[0] = file
    record = {"e": "start", "file": file, "path": path}
    if line is not None:
        record["line"] = line
    send(record)
    _running[nodeid] = {
        "file": file,
        "path": path,
        "line": line,
        "state": "pass",
        "ms": 0.0,
        "note": None,
        "errors": [],
        "sections": [],
    }


def pytest_assertrepr_compare(config, op, left, right):
    # Only noted: pytest's own explanation stays as it is.
    if op == "==":
        _compared[0] = (left, right)
    return None


@pytest.hookimpl(hookwrapper=True)
def pytest_runtest_makereport(item, call):
    outcome = yield
    report = outcome.get_result()
    excinfo = call.excinfo
    if excinfo is None or not report.failed:
        return
    file = _file_of_item(item)
    tb = excinfo.tb
    sides = None
    if isinstance(excinfo.value, AssertionError):
        # pytest's diff takes the right of `==` as what was expected.
        if _compared[0] is not None:
            left, right = _compared[0]
            sides = (right, left)
        else:
            sides = unittest_sides(tb)
    _compared[0] = None
    report._weep = {"line": place_in(tb, file), "file": file, "sides": sides}


def _reason(report):
    longrepr = report.longrepr
    if isinstance(longrepr, tuple) and len(longrepr) == 3:
        reason = str(longrepr[2])
        return reason[len("Skipped: ") :] if reason.startswith("Skipped: ") else reason
    return None


def pytest_runtest_logreport(report):
    test = _running.get(report.nodeid)
    if test is None:
        return
    test["ms"] += (getattr(report, "duration", 0) or 0) * 1000.0
    test["sections"] = list(getattr(report, "sections", []) or [])
    xfail = getattr(report, "wasxfail", None)
    if report.failed:
        test["state"] = "fail"
        place = getattr(report, "_weep", None) or {}
        hook = None if report.when == "call" else report.when
        test["errors"].append(
            _error(
                report.longrepr,
                file=place.get("file"),
                line=place.get("line"),
                sides=place.get("sides"),
                hook=hook,
            )
        )
    elif report.skipped and test["state"] != "fail":
        test["state"] = "skip"
        if xfail is not None:
            test["note"] = ("expected to fail: " + xfail) if xfail else "expected to fail"
        else:
            test["note"] = _reason(report)
    elif report.passed and report.when == "call" and xfail is not None:
        test["note"] = "passed, though expected to fail"


def pytest_runtest_logfinish(nodeid, location):
    test = _running.pop(nodeid, None)
    if test is None:
        return
    for title, content in test["sections"]:
        if not content or not title.startswith("Captured"):
            continue
        send(
            {
                "e": "out",
                "file": test["file"],
                "path": test["path"],
                "stream": "stderr" if "stderr" in title else "stdout",
                "text": content if content.endswith("\n") else content + "\n",
            }
        )
    record = {
        "e": "end",
        "file": test["file"],
        "path": test["path"],
        "state": test["state"],
        "ms": test["ms"],
        "errors": test["errors"],
    }
    if test["line"] is not None:
        record["line"] = test["line"]
    if test["note"]:
        record["note"] = test["note"]
    send(record)


def pytest_sessionfinish(session, exitstatus):
    _end_file()
    send({"e": "done", "errors": []})
