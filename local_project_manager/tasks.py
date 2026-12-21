"""Track cancellable work owned by one desktop session."""

import subprocess
import threading
from concurrent.futures import CancelledError
from contextlib import ExitStack, contextmanager
from tempfile import TemporaryFile
from time import monotonic


class TaskScope:
    def __init__(self):
        self.lock = threading.Lock()
        self.workers = {}
        self.closing = False

    @contextmanager
    def track(self):
        flag = threading.Event()
        with self.lock:
            self._register(flag, threading.current_thread())
        try:
            yield flag
        finally:
            self._finished(flag)

    def start(self, target, *args, flag=None):
        flag = flag if flag is not None else threading.Event()

        def run():
            try:
                target(flag, *args)
            finally:
                self._finished(flag)

        worker = threading.Thread(target=run, daemon=True)
        with self.lock:
            self._register(flag, worker)
            worker.start()
        return flag

    def _register(self, flag, worker):
        if self.closing:
            raise ValueError("盘点正在退出。")
        self.workers[flag] = worker

    def _finished(self, flag):
        with self.lock:
            self.workers.pop(flag, None)

    def cancel_all(self):
        with self.lock:
            self.closing = True
            for flag in self.workers:
                flag.set()

    def close(self, timeout=1.5):
        self.cancel_all()
        with self.lock:
            workers = set(self.workers.values()) - {threading.current_thread()}
        deadline = monotonic() + timeout
        for worker in workers:
            worker.join(max(0, deadline - monotonic()))


def check_canceled(flag):
    if flag is not None and flag.is_set():
        raise CancelledError


def read_process(command, *, cancel=None, timeout, input=None, **options):
    """Capture output and stop only the read-only helper started by this call."""
    if cancel is None:
        return subprocess.run(command, input=input, capture_output=True, timeout=timeout, **options)
    deadline = monotonic() + timeout if timeout is not None else None
    with ExitStack() as stack:
        stdin = subprocess.DEVNULL
        if input is not None:
            stdin = stack.enter_context(TemporaryFile())
            stdin.write(input)
            stdin.seek(0)
        check_canceled(cancel)
        process = stack.enter_context(subprocess.Popen(command, stdin=stdin, stdout=subprocess.PIPE,
                                                        stderr=subprocess.PIPE, **options))
        try:
            while True:
                check_canceled(cancel)
                remaining = deadline - monotonic() if deadline is not None else 0.1
                if remaining <= 0:
                    raise subprocess.TimeoutExpired(command, timeout)
                try:
                    out, err = process.communicate(timeout=min(0.1, remaining))
                except subprocess.TimeoutExpired:
                    continue
                check_canceled(cancel)
                return subprocess.CompletedProcess(command, process.returncode, out, err)
        except BaseException:
            process.kill()
            process.wait()
            raise
