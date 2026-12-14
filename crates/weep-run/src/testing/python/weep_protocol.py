# WEEP's test protocol for Python's runners, shared by WEEP's pytest
# plugin (weep_pytest) and its unittest runner (weep_unittest). A record is
# one line on the process's standard output: a marker, then a JSON object
# (`crates/weep-run/src/testing/web/protocol.rs` has the records and their
# fields). WEEP's own, written from Python's documented interfaces: the
# traceback's frames and the json module.

import json
import os
import pprint

MARK = "##weep-test:"

# Standard output as it was when this module was imported, before a runner
# could put a capture in its place (pytest's capture swaps descriptor 1 for
# a file while a test runs): the records go there whatever is captured.
try:
    _OUT = os.dup(1)
except OSError:
    _OUT = None


def send(record):
    """Writes one record, whole, on the run's standard output."""
    if _OUT is None:
        return
    # Nothing of the runner's own output is flushed first: a record may be
    # sent while a capture holds descriptor 1 (pytest's subtests report
    # inside the test), and a flush would put the runner's text into it.
    data = (MARK + json.dumps(record, ensure_ascii=True) + "\n").encode("ascii")
    while data:
        try:
            written = os.write(_OUT, data)
        except InterruptedError:
            continue
        except OSError:
            return
        data = data[written:]


def shown(value):
    """A value as a comparison shows it: a string as its text, anything
    else as pprint lays it out (a dict's keys sorted, long values broken
    over lines), so that a diff of two goes line by line."""
    if isinstance(value, str):
        return value
    try:
        return pprint.pformat(value, width=80)
    except Exception:
        try:
            return repr(value)
        except Exception:
            return "<unprintable %s>" % type(value).__name__


def same_file(a, b):
    try:
        return os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))
    except (TypeError, ValueError):
        return False


def place_in(tb, file):
    """The line of the deepest frame of traceback `tb` that runs in `file`
    (the test's own file): where the test failed, even when the exception
    came from deeper down."""
    line = None
    while tb is not None:
        if same_file(tb.tb_frame.f_code.co_filename, file):
            line = tb.tb_lineno
        tb = tb.tb_next
    return line


# The two arguments of unittest's equality assertions, by the names their
# parameters have in `unittest/case.py`.
_PAIRS = (
    ("first", "second"),
    ("seq1", "seq2"),
    ("list1", "list2"),
    ("tuple1", "tuple2"),
    ("d1", "d2"),
    ("set1", "set2"),
)


def unittest_sides(tb):
    """The two values of a failed `assertEqual` (and its kin) of unittest,
    read from the outermost frame of unittest's own in traceback `tb`: the
    first argument and the second, or None."""
    while tb is not None:
        frame = tb.tb_frame
        name = frame.f_code.co_name
        if frame.f_globals.get("__unittest") and name.startswith(("assert", "_baseAssert")):
            if "Not" in name:
                return None
            local = frame.f_locals
            for a, b in _PAIRS:
                if a in local and b in local:
                    return local[a], local[b]
        tb = tb.tb_next
    return None


def first_line(text):
    for line in str(text).splitlines():
        if line.strip():
            return line.strip()
    return ""
