"""A voice for Orca that makes no sound: it takes the place of speech-dispatcher, and writes
what it would say, one line each time.

    voice.py <socket> <file>
"""
import re
import socketserver
import sys
import threading

SAID = open(sys.argv[2], "a", buffering=1)
LAST = [0]


class Voice(socketserver.StreamRequestHandler):
    def answer(self, *lines):
        self.wfile.write("".join(f"{line}\r\n" for line in lines).encode())
        self.wfile.flush()

    def handle(self):
        while line := self.rfile.readline():
            word = line.decode(errors="replace").strip().upper()
            if word == "SPEAK":
                self.answer("230 OK RECEIVING DATA")
                text = b""
                while (part := self.rfile.readline()) not in (b".\r\n", b""):
                    text += part
                LAST[0] += 1
                n = LAST[0]
                SAID.write(" ".join(re.sub(r"<[^>]*>", " ", text.decode(errors="replace")).split()) + "\n")
                self.answer(f"225-{n}", "225 OK MESSAGE QUEUED")
                self.answer(f"701-{n}", "701-1", "701 BEGIN")
                self.answer(f"702-{n}", "702-1", "702 END")
            elif word.startswith(("CHAR", "KEY", "SOUND_ICON")):
                LAST[0] += 1
                SAID.write(line.decode(errors="replace").strip() + "\n")
                self.answer(f"225-{LAST[0]}", "225 OK MESSAGE QUEUED")
            elif word.startswith("LIST"):
                self.answer("249-none\ten\tnone", "249 OK")
            elif word.startswith("HISTORY"):
                self.answer("245-1", "245 OK CLIENT ID SENT")
            elif word.startswith("GET"):
                self.answer("251-0", "251 OK GET RETURNED")
            elif word == "QUIT":
                self.answer("231 HAPPY HACKING")
                return
            else:
                self.answer("208 OK")


class Server(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
    daemon_threads = True


threading.current_thread().name = "voice"
Server(sys.argv[1], Voice).serve_forever()
