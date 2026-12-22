def _weep_console():
    # WEEP's Python console driver (crates/weep-repl, docs/python.md, "The
    # console"), run as `python -u -c <this>`. It runs what the console sends
    # in __main__ as the interactive interpreter does and frames what the
    # code writes back (crates/weep-repl/src/frame.rs has the protocol).
    import ast
    import builtins
    import code
    import os
    import signal
    import sys

    main = sys.modules["__main__"].__dict__
    main.pop("_weep_console", None)
    sys.argv[:] = [""]
    out = sys.stdout.buffer
    inp = sys.stdin.buffer
    mark = b"\x00\x1bWEEP:"

    def frame(kind, data=b""):
        out.write(mark + kind.encode() + b":" + str(len(data)).encode() + b"\n" + data)
        out.flush()

    def read_frame():
        head = inp.readline()
        if not head:
            return None, ""
        kind, _, size = head.decode("ascii", "replace").strip().partition(" ")
        size = int(size or 0)
        data = b""
        while len(data) < size:
            more = inp.read(size - len(data))
            if not more:
                return None, ""
            data += more
        return kind, data.decode("utf-8", "replace")

    class Buffer:
        def __init__(self, stream):
            self.stream = stream

        def write(self, b):
            self.stream.write(bytes(b).decode("utf-8", "replace"))
            return len(b)

        def flush(self):
            pass

    class Stream:
        encoding = "utf-8"
        errors = "backslashreplace"
        closed = False

        def __init__(self, kind, fd, name):
            self.kind, self.fd, self.name = kind, fd, name
            self.buffer = Buffer(self)

        def write(self, s):
            if not isinstance(s, str):
                raise TypeError("write() argument must be str, not %s" % type(s).__name__)
            if s:
                frame(self.kind, s.encode("utf-8", "backslashreplace"))
            return len(s)

        def writelines(self, lines):
            for line in lines:
                self.write(line)

        def flush(self):
            pass

        def isatty(self):
            return False

        def writable(self):
            return True

        def readable(self):
            return False

        def fileno(self):
            return self.fd

    def ask(prompt):
        frame("i", str(prompt).encode("utf-8", "backslashreplace"))
        kind, data = read_frame()
        if kind is None:
            raise EOFError
        return data

    class Stdin:
        encoding = "utf-8"
        errors = "strict"
        closed = False
        name = "<stdin>"

        def readline(self, size=-1):
            return ask("") + "\n"

        def read(self, size=-1):
            return self.readline()

        def readlines(self, hint=-1):
            return [self.readline()]

        def __iter__(self):
            return self

        def __next__(self):
            return self.readline()

        def isatty(self):
            return False

        def readable(self):
            return True

        def fileno(self):
            return 0

        def close(self):
            pass

    def weep_input(prompt=""):
        return ask(prompt)

    builtins.input = weep_input
    sys.stdin = Stdin()
    sys.stdout = Stream("o", 1, "<stdout>")
    sys.stderr = Stream("e", 2, "<stderr>")

    class Interpreter(code.InteractiveInterpreter):
        status = "ok"

        def showtraceback(self):
            kind = sys.exc_info()[0]
            self.status = "interrupted" if kind is KeyboardInterrupt else "error"
            super().showtraceback()

        def showsyntaxerror(self, filename=None, **kw):
            self.status = "error"
            super().showsyntaxerror(filename, **kw)

    interpreter = Interpreter(main)

    def run(source):
        # Every statement, the last expression's value shown as the
        # interactive interpreter shows it (and kept in `_`).
        interpreter.status = "ok"
        try:
            tree = compile(source, "<console>", "exec", ast.PyCF_ONLY_AST)
        except (SyntaxError, ValueError, OverflowError):
            interpreter.showsyntaxerror("<console>")
            return
        body = tree.body
        last = body.pop() if body and isinstance(body[-1], ast.Expr) else None
        if body:
            interpreter.runcode(compile(ast.Module(body, []), "<console>", "exec"))
        if last is not None and interpreter.status == "ok":
            interpreter.runcode(compile(ast.Interactive([last]), "<console>", "single"))

    def quiet():
        if hasattr(signal, "SIGINT"):
            signal.signal(signal.SIGINT, signal.SIG_IGN)

    def interruptible():
        if hasattr(signal, "SIGINT"):
            signal.signal(signal.SIGINT, signal.default_int_handler)

    # Ctrl+C before the first run reaches nothing either.
    quiet()
    frame("r", ("Python %s on %s" % (sys.version.replace("\n", " "), sys.platform)).encode())
    startup = os.environ.get("PYTHONSTARTUP")
    if startup and os.path.isfile(startup):
        interruptible()
        try:
            with open(startup, encoding="utf-8") as f:
                interpreter.runcode(compile(f.read(), startup, "exec"))
        except KeyboardInterrupt:
            pass
    while True:
        # Ctrl+C between runs reaches nothing (a frame half read stays whole).
        quiet()
        try:
            kind, source = read_frame()
        except KeyboardInterrupt:
            continue
        if kind is None:
            break
        if kind != "x":
            continue
        interruptible()
        try:
            run(source)
        except KeyboardInterrupt:
            # Between the two parts of a run.
            interpreter.status = "interrupted"
            sys.stderr.write("KeyboardInterrupt\n")
        quiet()
        frame("d", interpreter.status.encode())


_weep_console()
