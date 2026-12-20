# WEEP's runner for unittest, started as `python -m weep_unittest` with its
# folder first on PYTHONPATH, in place of `python -m unittest`: the same
# arguments, unittest's own loader and its own text on standard error, and
# beside it WEEP's test protocol (weep_protocol). Each test's output is
# kept for its row, as unittest's `-b` keeps it. WEEP's own, written from
# unittest's public interfaces (`unittest.main`, `TextTestRunner`,
# `TextTestResult`).

import inspect
import platform
import sys
import time
import traceback
import unittest

from weep_protocol import first_line, place_in, send, shown, unittest_sides

FILE_ROW = "(file)"


def _module_file(module_name):
    module = sys.modules.get(module_name)
    file = getattr(module, "__file__", None)
    return file or module_name


def _where(test):
    """The file of a test's module, its path (classes, then the method) and
    the line of its method."""
    cls = type(test)
    method_name = getattr(test, "_testMethodName", None) or str(test)
    path = cls.__qualname__.split(".") + [method_name]
    line = None
    method = getattr(cls, method_name, None)
    try:
        code = inspect.unwrap(method).__code__
        line = code.co_firstlineno
    except (AttributeError, TypeError, ValueError):
        pass
    return _module_file(cls.__module__), path, line


def _holder_place(test):
    """What failed outside any test (`setUpClass (pkg.mod.TestA)`, a module
    that could not be imported): its module's file and what failed."""
    description = getattr(test, "description", None)
    if description is not None:
        # `_ErrorHolder`: `setUpModule (pkg.mod)`, `setUpClass (pkg.mod.TestA)`.
        hook, _, rest = description.partition(" (")
        name = rest.rstrip(")")
        while name and name not in sys.modules:
            name = name.rpartition(".")[0]
        return _module_file(name or rest.rstrip(")")), hook
    # A name the loader could not load: `unittest.loader._FailedTest`.
    return getattr(test, "_testMethodName", str(test)), None


def _is_holder(test):
    return type(test).__name__ in ("_ErrorHolder", "_FailedTest", "ModuleImportFailure")


def _each(suite):
    for test in suite:
        if isinstance(test, unittest.TestSuite):
            yield from _each(test)
        else:
            yield test


class WeepResult(unittest.TextTestResult):
    """unittest's text result, which also writes the protocol."""

    def __init__(self, stream, descriptions, verbosity, **kwargs):
        super().__init__(stream, descriptions, verbosity, **kwargs)
        self.buffer = True
        self._weep = None

    def startTestRun(self):
        super().startTestRun()
        send({"e": "run", "runner": "unittest", "version": platform.python_version()})

    def startTest(self, test):
        if not _is_holder(test):
            file, path, line = _where(test)
            record = {"e": "start", "file": file, "path": path}
            if line is not None:
                record["line"] = line
            send(record)
            self._weep = {
                "file": file,
                "path": path,
                "line": line,
                "state": "pass",
                "note": None,
                "errors": [],
                "started": time.perf_counter(),
            }
        super().startTest(test)

    def _error(self, test, err, prefix=None):
        kind, value, tb = err
        file = self._weep["file"] if self._weep else None
        message = "".join(traceback.format_exception_only(kind, value)).strip()
        if prefix:
            message = prefix + " " + message
        # Read before unittest's own text of it, which cuts unittest's
        # frames (the assertion's, holding the two values) off the chain.
        line = place_in(tb, file) if file else None
        sides = unittest_sides(tb) if issubclass(kind, AssertionError) else None
        error = {"message": message, "stack": self._exc_info_to_string(err, test).rstrip()}
        if line is not None:
            error["file"] = file
            error["line"] = line
        if sides is not None:
            error["expected"] = shown(sides[0])
            error["actual"] = shown(sides[1])
        return error

    def _failed(self, test, err):
        if _is_holder(test):
            file, hook = _holder_place(test)
            error = self._error(test, err)
            if hook:
                error["hook"] = hook
            send({"e": "file-end", "file": file, "errors": [error]})
            return
        if self._weep is not None:
            self._weep["state"] = "fail"
            self._weep["errors"].append(self._error(test, err))

    def addFailure(self, test, err):
        self._failed(test, err)
        super().addFailure(test, err)

    def addError(self, test, err):
        self._failed(test, err)
        super().addError(test, err)

    def addSubTest(self, test, subtest, err):
        if err is not None and self._weep is not None:
            self._weep["state"] = "fail"
            describe = getattr(subtest, "_subDescription", None)
            prefix = describe() if callable(describe) else None
            self._weep["errors"].append(self._error(test, err, prefix))
        super().addSubTest(test, subtest, err)

    def addSkip(self, test, reason):
        if _is_holder(test):
            # A class or module skipped as a whole: its tests never start.
            pass
        elif self._weep is not None and self._weep["state"] != "fail":
            self._weep["state"] = "skip"
            self._weep["note"] = reason
        super().addSkip(test, reason)

    def addExpectedFailure(self, test, err):
        if self._weep is not None:
            self._weep["state"] = "skip"
            self._weep["note"] = "expected to fail: " + first_line(err[1])
        super().addExpectedFailure(test, err)

    def addUnexpectedSuccess(self, test):
        if self._weep is not None:
            self._weep["state"] = "fail"
            self._weep["errors"].append({"message": "passed, though expected to fail"})
        super().addUnexpectedSuccess(test)

    def stopTest(self, test):
        weep, self._weep = self._weep, None
        if weep is not None:
            # The test's output, as `-b` keeps it, for its row.
            for stream, buffer in (
                ("stdout", getattr(self, "_stdout_buffer", None)),
                ("stderr", getattr(self, "_stderr_buffer", None)),
            ):
                text = buffer.getvalue() if buffer is not None else ""
                if text:
                    send(
                        {
                            "e": "out",
                            "file": weep["file"],
                            "path": weep["path"],
                            "stream": stream,
                            "text": text if text.endswith("\n") else text + "\n",
                        }
                    )
        super().stopTest(test)
        if weep is not None:
            record = {
                "e": "end",
                "file": weep["file"],
                "path": weep["path"],
                "state": weep["state"],
                "ms": (time.perf_counter() - weep["started"]) * 1000.0,
                "errors": weep["errors"],
            }
            if weep["line"] is not None:
                record["line"] = weep["line"]
            if weep["note"]:
                record["note"] = weep["note"]
            send(record)

    def stopTestRun(self):
        super().stopTestRun()
        send({"e": "done", "errors": []})


class WeepRunner(unittest.TextTestRunner):
    """unittest's text runner with WEEP's result, which first names every
    test the run has, with its place."""

    resultclass = WeepResult

    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        # `run` hands the runner's `buffer` to the result: always on.
        self.buffer = True

    def run(self, test):
        files = {}
        for one in _each(test):
            if _is_holder(one):
                continue
            file, path, line = _where(one)
            files.setdefault(file, []).append((path, line))
        for file, tests in files.items():
            send({"e": "file", "file": file, "count": len(tests)})
            for path, line in tests:
                record = {"e": "found", "file": file, "path": path}
                if line is not None:
                    record["line"] = line
                send(record)
        return super().run(test)


def main():
    # As `python -m unittest` names itself in its usage.
    sys.argv[0] = "python -m unittest"
    unittest.main(module=None, testRunner=WeepRunner)


if __name__ == "__main__":
    main()
