"""Clicks Play in the real launcher window on Windows and checks what #25704 changed. Nothing leaves the scratch folder."""
import ctypes as c, ctypes.wintypes as w, json, os, shutil, subprocess as sp, sys, threading, time, hashlib
from pathlib import Path
from PIL import ImageGrab
u, k = c.WinDLL('user32', use_last_error=True), c.WinDLL('kernel32', use_last_error=True)
u.SetProcessDPIAware()
LAUNCHER, GAME, REAL, OUT = (Path(a).resolve() for a in sys.argv[1:5]); OUT.mkdir(exist_ok=True)
S = Path(os.environ['RUNNER_TEMP']) / 'play'; shutil.rmtree(S, ignore_errors=True); T = S / 'switches'; T.mkdir(parents=True)
H = S / 'launcher'; VER = H / 'versions'; VER.mkdir(parents=True)
env = dict(os.environ, HORIZON_LAUNCHER_HOME=str(H), HORIZON_HOME=str(S/'game'), HORIZON_LAUNCHER_LOCATION_FILE=str(S/'location.json'),
  XDG_DATA_HOME=str(S/'data'), XDG_CONFIG_HOME=str(S/'config'), HORIZON_LAUNCHER_TRASH=str(S/'trash'), HORIZON_LAUNCHER_CLIPBOARD=str(S/'clip'),
  HORIZON_LAUNCHER_DESKTOP=str(S/'desktop'), HORIZON_LAUNCHER_NO_SELF_UPDATE='1', HORIZON_NO_AUDIO='1', HORIZON_NO_KEYCHAIN='1',
  HORIZON_TELEMETRY_URL='off', HORIZON_LAUNCHER_PAGE='home', HORIZON_LAUNCHER_DEVELOPER_OFFLINE='1', HZ_TEST_DIR=str(T))
results = []
def check(name, ok, note=''):
    results.append((name, bool(ok), str(note))); print(('PASS ' if ok else 'FAIL ') + name + (f'  [{note}]' if note != '' else ''), flush=True)
def shot(name): ImageGrab.grab(all_screens=True).save(OUT / f'{name}.png')

# --- windows and processes
ENUM = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
def windows():
    found = []
    def one(h, _):
        a, b = c.create_unicode_buffer(256), c.create_unicode_buffer(256); u.GetClassNameW(h, a, 256); u.GetWindowTextW(h, b, 256)
        pid = w.DWORD(); u.GetWindowThreadProcessId(h, c.byref(pid)); found.append((h, a.value, b.value, pid.value, bool(u.IsWindowVisible(h)))); return True
    u.EnumWindows(ENUM(one), 0); return found
def image(pid):
    h = k.OpenProcess(0x1000, False, pid)
    if not h: return None
    b, n, code = c.create_unicode_buffer(1024), w.DWORD(1024), w.DWORD()
    k.GetExitCodeProcess(h, c.byref(code)); ok = k.QueryFullProcessImageNameW(h, 0, b, c.byref(n)); k.CloseHandle(h)
    return b.value if ok and code.value == 259 else None
def pids():
    a, n = (w.DWORD * 4096)(), w.DWORD(); c.WinDLL('psapi').EnumProcesses(a, c.sizeof(a), c.byref(n)); return list(a[:n.value // 4])
def games():
    out = []
    for p in pids():
        i = image(p)
        if i and i.lower().endswith('horizon-client.exe'): out.append((p, i))
    return out
consoles, watching = {}, True
start_consoles = {x[0] for x in windows() if x[4] and x[1] in ('ConsoleWindowClass', 'CASCADIA_HOSTING_WINDOW_CLASS')}
def watch():
    while watching:
        for h, cls, title, pid, vis in windows():
            if vis and h not in start_consoles and cls in ('ConsoleWindowClass', 'CASCADIA_HOSTING_WINDOW_CLASS'): consoles[h] = (cls, title, image(pid))
        time.sleep(.02)
threading.Thread(target=watch, daemon=True).start()

class Window:
    def __init__(self, instance):
        cli('instance', 'select', instance); self.log = open(OUT / 'launcher.log', 'ab'); self.p = sp.Popen([str(LAUNCHER)], env=env, stdout=self.log, stderr=self.log, cwd=S)
        for _ in range(120):
            self.h = next((x[0] for x in windows() if x[3] == self.p.pid and x[4] and x[2]), None)
            if self.h: break
            time.sleep(.25)
        if not self.h: shot('no-window'); raise SystemExit(f'the launcher opened no window; exit {self.p.poll()}; {windows()}')
        u.MoveWindow(self.h, 0, 0, 1200, 800, True); u.SetForegroundWindow(self.h); time.sleep(6)
    def at(self, x, y):
        r = w.RECT(); u.GetWindowRect(self.h, c.byref(r)); return r.left + x, r.top + y  # the title bar is drawn by the launcher
    def click(self, x, y):
        u.SetForegroundWindow(self.h); u.SetCursorPos(*self.at(x, y)); time.sleep(.3); u.mouse_event(2, 0, 0, 0, 0); time.sleep(.08); u.mouse_event(4, 0, 0, 0, 0)
    def play(self): self.click(213, 360)
    def lag(self):
        """How long the window takes to answer a message, in ms (5000 = it didn't)."""
        t, r = time.perf_counter(), c.c_size_t(); u.SendMessageTimeoutW(self.h, 0, 0, 0, 2, 5000, c.byref(r)); return (time.perf_counter() - t) * 1000
    def close(self):
        u.PostMessageW(self.h, 0x10, 0, 0)
        try: self.p.wait(15); return True
        except sp.TimeoutExpired: self.p.kill(); return False
def cli(*a):
    r = sp.run([str(LAUNCHER), *a], env=env, capture_output=True, text=True, timeout=60); return r.stdout + r.stderr
def until(f, s=30, step=.05):
    end = time.time() + s
    while time.time() < end:
        v = f()
        if v: return v
        time.sleep(step)
    return None
def info():
    try: return (T / 'game.txt').read_text().splitlines()
    except OSError: return None
def quit_game(code=0):
    (T / 'quit').write_text(str(code)); ok = until(lambda: not games(), 15); (T / 'game.txt').unlink(missing_ok=True); return ok
def slot_files():
    g = list((H / 'run').glob('*/game')) if (H / 'run').exists() else []; return sum(len(f) for x in g for _, _, f in os.walk(x))

def version(tag_from, client):
    tag = 'developer-' + hashlib.sha256(tag_from.encode()).hexdigest(); d = VER / tag; shutil.copytree(GAME, d); shutil.copy(client, d / 'horizon-client.exe')
    r = d / '.local/horizon-client/26.3'; r.mkdir(parents=True); (r / 'horizon-resources.json').write_text('{"schema": 7, "minecraft": "26.3"}')  # a marker, no game files
    (d / 'developer.json').write_text(json.dumps({'revision': os.environ['GAME_REVISION']})); (d / '.installed').write_text(''); return tag
api = sp.run([str(REAL), '--launch-api'], capture_output=True, text=True); (T / 'launch-api.json').write_text(api.stdout); check('the public Nightly answers --launch-api', '--developer-single-player' in api.stdout)
tags = {n: version(n, x) for n, x in (('talk', sys.argv[5]), ('real', REAL), ('broken', sys.argv[5]))}
print('files per version:', sum(len(f) for _, _, f in os.walk(VER / tags['talk'])))
(H / 'settings.json').write_text(json.dumps({'instance_versions_migrated': True, 'native_consents_migrated': True, 'ping_notice_seen': True, 'ping_off': True, 'welcomed': True, 'owner_notice_seen': True, 'install_new_versions': False}))
print(cli('data', 'deny', 'all').strip()[-200:])  # answers the first start's question
for n, t in tags.items(): print(cli('instance', 'create', n).strip()[-80:], '|', cli('instance', 'version', n, t).strip()[-80:])

def started(win, name):
    """Presses Play; returns the game's facts, the slowest answer of the window and the seconds it took."""
    (T / 'game.txt').unlink(missing_ok=True); t = time.time(); win.play(); worst, busy = 0, 0
    while not info() and time.time() - t < 60:
        worst = max(worst, win.lag()); busy = max(busy, slot_files()); time.sleep(.01)
    return info(), worst, time.time() - t, busy

try:
    print('\n1. Play twice, output, exit'); win = Window('talk'); shot('1-home')
    for n in (1, 2):
        g, worst, took, files = started(win, n)
        check(f'Play {n}: the game process exists', g and image(int(g[0])), f'{took:.1f} s after the click')
        if not g: shot(f'1-no-game-{n}'); raise SystemExit('no game')
        check(f'Play {n}: it runs from the staged run folder', str(H / 'run').lower() in g[1].lower() and g[1].lower().endswith('\\game\\horizon-client.exe'), g[1])
        check(f'Play {n}: the run folder is complete', slot_files() >= 1000, f'{slot_files()} files')
        check(f'Play {n}: the game has no console window', g[2] == 'false'); check(f'Play {n}: the window kept answering', worst < 500, f'slowest answer {worst:.0f} ms')
        time.sleep(2); shot(f'1-running-{n}'); check(f'Play {n}: the game ended', quit_game(0)); time.sleep(2); shot(f'1-after-quit-{n}')
    g, *_ = started(win, 3); quit_game(3); time.sleep(2); shot('1-crash-shows-last-line'); check('the launcher closes', win.close())

    print('\n2. Closing after a start leaves the game'); win = Window('talk'); g, *_ = started(win, 4); time.sleep(1); check('the launcher closed', win.close())
    a = (T / 'tick').read_text(); time.sleep(3); check('the game keeps running', image(int(g[0])) and (T / 'tick').read_text() != a, f"tick {a} -> {(T / 'tick').read_text()}")
    print('   Play from a new window while that game runs'); win = Window('talk'); (T / 'game.txt').unlink(); win.play(); time.sleep(6); shot('2-second-while-running')
    check('it starts no second game', len(games()) == 1 and not info(), games()); check('the window answers', win.lag() < 500)
    quit_game(0); g, *_ = started(win, 5); check('Play works again after that game ended', g); quit_game(0); check('the launcher closes', win.close())

    print('\n3. Closing during a start: before the folder is set up'); (T / 'slow').write_text(''); win = Window('talk'); (T / 'game.txt').unlink(missing_ok=True); win.play(); time.sleep(2.5); shot('3-starting')
    check('the launcher closed', win.close()); time.sleep(9); check('no game was left behind', not games() and not info(), games()); (T / 'slow').unlink()
    print('\n4. Closing during a start: while the folder is being copied')
    hit = 0
    for n in range(4):
        shutil.rmtree(H / 'run', ignore_errors=True); win = Window('talk'); (T / 'game.txt').unlink(missing_ok=True); win.play()
        seen = until(lambda: slot_files() > 20 + 300 * n, 20, .002); u.PostMessageW(win.h, 0x10, 0, 0); early = not info(); files = slot_files()
        try: win.p.wait(15); closed = True
        except sp.TimeoutExpired: win.p.kill(); closed = False
        time.sleep(4); left = games(); hit += early and not left
        # Closed before its process was created: no game. Created by then: a whole, running game, as when closing later.
        whole = not left or (len(left) == 1 and info() is not None)
        check(f'close {n + 1} at {files} files: launcher gone, no half-started game', closed and whole, 'no game' if not left else 'game had started and runs'); left and quit_game(0)
    check('at least one close landed during the copy', hit, hit)

    print('\n5. Failed starts show an error'); win = Window('broken'); (T / 'armed').write_text(''); win.play(); time.sleep(6); shot('5-not-a-program')
    check('not a program: no game, the window answers', not games() and win.lag() < 500); check('the launcher closes', win.close())
    win = Window('talk'); g, *_ = started(win, 6); quit_game(0); time.sleep(1); locks = list((H / 'run').glob('*/run.lock'))
    import msvcrt; held = []
    for l in locks:
        f = open(l, 'r+b'); ov = (c.c_byte * 32)(); r = k.LockFileEx(w.HANDLE(msvcrt.get_osfhandle(f.fileno())), 3, 0, 0xffffffff, 0xffffffff, ov); held.append((f, r))
    (T / 'game.txt').unlink(missing_ok=True); win.play(); time.sleep(5); shot('5-run-folder-locked'); check('locked run folder: no game, the window answers', all(r for _, r in held) and held and not games() and win.lag() < 500, f'{len(held)} locks')
    for f, _ in held: f.close()
    g, *_ = started(win, 7); check('Play works once the folder is free', g); quit_game(0); check('the launcher closes', win.close())

    print('\n6. The public Nightly itself, without Minecraft files'); win = Window('real'); (H / 'run').exists(); win.play(); staged = lambda: [g for g in games() if '\\run\\' in g[1].lower()]; seen = until(staged, 40, .01); check('its process was created from the staged folder', seen and str(H / 'run').lower() in seen[0][1].lower(), seen)
    ended = until(lambda: not staged(), 20); time.sleep(1); shot('6-real-client'); print('   it ended by itself:', bool(ended))
    for g in staged(): k.TerminateProcess(k.OpenProcess(1, False, g[0]), 1)
    time.sleep(3); shot('6-real-client-ended'); check('its end was noticed (picture)', not staged() and win.lag() < 500); check('the launcher closes', win.close())
finally:
    for p, _ in games(): k.TerminateProcess(k.OpenProcess(1, False, p), 1)
    watching = False; time.sleep(.1); 
    # Known: the question a developer build is asked for account-free Play (HORIZON_LAUNCHER_DEVELOPER_OFFLINE) opens one. Nothing else may.
    asked = len(list(T.glob('asked-*'))) + 1; titles = [v[1] for v in consoles.values()]; print('consoles:', len(titles), 'questions:', asked, sorted(set(titles)))
    check('no console window from anything but the developer-only question', len(titles) <= asked and all('\\versions\\' in t or t == 'Terminal' for t in titles) and titles.count('Terminal') <= 1, titles)
    for f in (H / 'logs').glob('*.log'): shutil.copy(f, OUT / f'home-{f.name}')
    bad = [r for r in results if not r[1]]; print(f'\n{len(results) - len(bad)} passed, {len(bad)} failed'); (OUT / 'results.json').write_text(json.dumps(results, indent=1))
sys.exit(bool(bad))
