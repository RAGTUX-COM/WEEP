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

    def read_raw():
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

    # Ctrl+C: on Unix SIGINT to the process group. Windows has no such
    # signal for a process without a console of WEEP's; the session sends a
    # `c` frame instead, which a thread reading the frames turns into a
    # Ctrl+C event on the console this process has of its own (started with
    # CREATE_NO_WINDOW): it and what its code started get it, as a group
    # gets SIGINT. Idle, the handler ignores it.
    running = [False]
    if sys.platform == "win32":
        import io
        import queue
        import threading

        # A process started by one that ignores Ctrl+C (a new process group's,
        # as a CI runner's or a detached launcher's are) inherits that, and
        # the event below would reach nobody: taken again here, for this
        # process and what its code starts.
        try:
            import ctypes

            ctypes.windll.kernel32.SetConsoleCtrlHandler(None, False)
        except (ImportError, AttributeError, OSError):
            pass

        # The frames' pipe on a descriptor of its own that no child gets:
        # while a read waits on it, Windows holds up every other call on the
        # same pipe, a child's start among them. The code's processes get
        # NUL as their input (`dup2` sets the standard handle too).
        # Unbuffered: a daemon thread blocked in a buffered reader's lock
        # breaks the interpreter's shutdown (an exit(3) ends in a crash).
        own = os.dup(0)
        null = os.open(os.devnull, os.O_RDONLY)
        os.dup2(null, 0)
        os.close(null)
        inp = io.FileIO(own, "rb", closefd=False)
        frames = queue.Queue()

        def pump():
            while True:
                kind, data = read_raw()
                if kind == "c":
                    if running[0]:
                        try:
                            os.kill(0, signal.CTRL_C_EVENT)
                        except OSError:
                            import _thread

                            _thread.interrupt_main()
                    continue
                frames.put((kind, data))
                if kind is None:
                    return

        threading.Thread(target=pump, name="weep-frames", daemon=True).start()

        def read_frame():
            # A short wait at a time, so a Ctrl+C is taken meanwhile.
            while True:
                try:
                    return frames.get(timeout=0.1)
                except queue.Empty:
                    pass

    else:
        read_frame = read_raw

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

    # The value a dotted name stands for, found without running any code of
    # the user's: a property (or any other descriptor written in Python) is
    # not evaluated, `__getattr__` and `__getattribute__` are not asked, so
    # what such a value has is not completed (LookupError).
    def value_of(parts):
        import inspect
        import types

        names = main if parts[0] in main else vars(builtins)
        value = names[parts[0]]
        for part in parts[1:]:
            found = inspect.getattr_static(value, part)
            kind = type(found)
            if kind in (classmethod, staticmethod):
                found = found.__func__
            elif kind in (types.MemberDescriptorType, types.GetSetDescriptorType):
                # A slot, or a field of a type written in C.
                try:
                    found = kind.__get__(found, value, type(value))
                except TypeError:
                    pass
            elif kind not in (
                types.FunctionType,
                types.MethodDescriptorType,
                types.WrapperDescriptorType,
                types.ClassMethodDescriptorType,
            ) and inspect.getattr_static(kind, "__get__", None) is not None:
                raise LookupError(part)
            value = found
        return value

    # The names that complete `word`, from what this interpreter has now:
    # globals, builtins and keywords; after a dot what the value before it
    # lists (`dir`, the one place where the user's code, a `__dir__`, can
    # run).
    def names_for(word):
        import keyword

        before, dot, last = word.rpartition(".")
        if dot:
            found = dir(value_of(before.split(".")))
        else:
            found = list(main) + list(vars(builtins)) + keyword.kwlist
            found += getattr(keyword, "softkwlist", [])
        names = set()
        for name in found:
            if type(name) is not str or name == last or not name.startswith(last):
                continue
            # Private names only once an underscore is typed.
            if "\n" in name or (name.startswith("_") and not last.startswith("_")):
                continue
            if dot or name != "__builtins__":
                names.add(before + dot + name)
        return sorted(names, key=lambda n: (n.lower(), n))

    # What completes the word at the end of `text`. Asked between runs it is
    # a run of its own to Ctrl+C: an interrupt ends it with no names, and
    # the namespace and the console stay.
    def complete(text):
        end = len(text)
        start = end
        while start > 0 and (text[start - 1].isalnum() or text[start - 1] in "_."):
            start -= 1
        word = text[start:end]
        names = []
        if word and not word[0].isdigit():
            idle = not running[0]
            try:
                try:
                    if idle:
                        interruptible()
                    names = names_for(word)
                finally:
                    if idle:
                        quiet()
            except Exception:
                pass
            except BaseException:
                # The entry that waits for a line is interrupted as ever.
                if not idle:
                    raise
                quiet()
        frame("c", "\n".join([word] + names[:500]).encode("utf-8", "backslashreplace"))

    def ask(prompt):
        frame("i", str(prompt).encode("utf-8", "backslashreplace"))
        while True:
            kind, data = read_frame()
            if kind is None:
                raise EOFError
            if kind == "t":
                complete(data)
                continue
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
        running[0] = False
        if hasattr(signal, "SIGINT"):
            signal.signal(signal.SIGINT, signal.SIG_IGN)

    def interruptible():
        if hasattr(signal, "SIGINT"):
            signal.signal(signal.SIGINT, signal.default_int_handler)
        running[0] = True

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
        if kind == "t":
            complete(source)
            continue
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
