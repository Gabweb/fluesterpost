#!/usr/bin/env python3
"""Plays raw recordings (16 bits, 16 kHz, mono) to the core in real time and prints what the user would see.

    tests/live.py CORE MODEL_FOLDER CLIP.raw...

It checks: each clip shows early words and ends with a text, a dropped recording gets none, and the network is blocked."""
import json, os, signal, stat, subprocess, sys, tempfile, threading, time, queue

core, folder, clips = sys.argv[1], sys.argv[2], sys.argv[3:]
work = tempfile.mkdtemp()
current, recorder = f"{work}/current", f"{work}/recorder"
# In place of `pw-record`: the clip, then quiet until the core stops it.
open(recorder, "w").write(f"""#!{sys.executable}
import sys, time
data, start, at = open("{current}", "rb").read(), time.monotonic(), 0
while True:
    sys.stdout.buffer.write(data[at:at + 3200].ljust(3200, b"\\0")); sys.stdout.buffer.flush()
    at += 3200
    time.sleep(max(0, start + at / 32000 - time.monotonic()))
""")
os.chmod(recorder, stat.S_IRWXU)

process = subprocess.Popen([core, "--model-folder", folder, "--recorder", recorder], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
events = queue.Queue()
threading.Thread(target=lambda: [events.put((time.monotonic(), json.loads(line))) for line in process.stdout], daemon=True).start()
def tell(**message): process.stdin.write(json.dumps(message) + "\n"); process.stdin.flush()
def wait(*names, timeout=30):
    end = time.monotonic() + timeout
    while True:
        at, event = events.get(timeout=max(0.01, end - time.monotonic()))
        if event["event"] in names: return at, event

begin = time.monotonic()
while True:
    state = wait("model", timeout=300)[1]["state"]
    print(f"model: {state} after {time.monotonic() - begin:.1f} s")
    if state == "ready": break
# The engine is the child with the model.
children = open(f"/proc/{process.pid}/task/{process.pid}/children").read().split()
assert len(children) == 1, children
for pid in [process.pid, *children]:
    status = open(f"/proc/{pid}/status").read()
    assert "Seccomp:\t2" in status and "NoNewPrivs:\t1" in status, "no sandbox"

for number, clip in enumerate(clips, 1):
    data = open(clip, "rb").read()
    open(current, "wb").write(data)
    seconds = len(data) / 32000
    tell(command="start", id=number)
    start, _ = wait("recording")
    first, count, changed, last, stopped = None, 0, 0, "", None
    while True:
        if stopped is None and time.monotonic() - start >= seconds:
            tell(command="stop"); stopped = time.monotonic()
        try: at, event = events.get(timeout=0.02)
        except queue.Empty:
            assert time.monotonic() - start < seconds + 30, "no final text"
            continue
        assert event.get("id") == number, event
        if event["event"] == "partial":
            first = first or at - start; count += 1
            changed += not event["settled"].startswith(last); last = event["settled"]
        elif event["event"] == "final": break
        else: assert event["event"] in ("level", "recording"), event
    assert event["text"], "empty"
    assert count or seconds < 2.5, "no partial text"
    shown = f"{first:.1f} s" if first else "-"
    print(f"{os.path.basename(clip)}: {seconds:.1f} s, first words {shown}, {count} partial, settled changed {changed}, wait {at - stopped:.2f} s\n   {event['text']}")

ticks = open(f"/proc/{children[0]}/stat").read().rsplit(")", 1)[1].split()
print(f"processor time of the engine: {(int(ticks[11]) + int(ticks[12])) / os.sysconf('SC_CLK_TCK'):.2f} s")

# A dropped recording gives no text, and the next one works at once.
tell(command="start", id=100); wait("recording"); time.sleep(1); tell(command="cancel")
tell(command="start", id=101); assert wait("recording")[1]["id"] == 101
tell(command="stop"); assert wait("final")[1]["id"] == 101

# The engine stops: the recording fails, and a new engine works.
tell(command="start", id=102); wait("recording")
os.kill(int(children[0]), signal.SIGKILL)
assert wait("error")[1]["id"] == 102
for number in range(103, 200):
    tell(command="start", id=number)
    if wait("recording", "error")[1]["event"] == "recording": break
    time.sleep(0.1)
tell(command="stop"); assert wait("final")[1]["id"] == number
process.stdin.close(); assert process.wait(10) == 0
print("ok")
