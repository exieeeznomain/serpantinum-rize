"""Run under dbus-run-session after cargo build --release. No online audio."""
import json, os, pathlib, shutil, socket, subprocess, tempfile, time

with tempfile.TemporaryDirectory() as tmp:
    root=pathlib.Path(tmp)
    exe=root/'votify-dock'
    shutil.copy(pathlib.Path(os.getenv('CARGO_TARGET_DIR','target'))/'release/votify-dock',exe)
    for name,script in [('wpctl','echo "$@" > "$XDG_RUNTIME_DIR/volume.txt"'),('yt-dlp','while test -f "$XDG_RUNTIME_DIR/hold"; do sleep .02; done; echo https://example.invalid/silence'),('ffplay','if test -f "$XDG_RUNTIME_DIR/fail"; then sleep 1.2; exit 0; fi\nexec /usr/bin/ffplay -nodisp -autoexit -vn -loglevel error -f lavfi -i anullsrc=d=45')]:
        f=root/name
        f.write_text('#!/bin/sh\n'+script+'\n')
        f.chmod(0o700)
    env=dict(os.environ, XDG_RUNTIME_DIR=tmp, PATH=tmp+':'+os.environ['PATH'], HTTPS_PROXY='http://127.0.0.1:1',SDL_AUDIODRIVER='dummy')
    proc=subprocess.Popen([exe,'--player'],env=env)
    def ctl(*args):
        return subprocess.check_output(['playerctl','-p','votify',*args],text=True,timeout=3).strip()
    try:
        sock=socket.socket(socket.AF_UNIX)
        sock.settimeout(6)
        for _ in range(100):
            if (root/'votify-dock.sock').exists(): break
            time.sleep(.02)
        sock.connect(str(root/'votify-dock.sock'))
        reader=sock.makefile()
        tracks=[dict(id=str(i),artist='Votify',title='Тест '+str(i),duration=45,cover='https://example.invalid/cover.jpg',url='https://example.invalid/',thumbnail='',platform='youtube') for i in range(2)]
        def wait_for(index):
            while True:
                state=json.loads(reader.readline())
                assert not state['error'],state
                if state['track'] and not state['loading'] and state['track']['id']==str(index): break
            assert ctl('metadata','title')==tracks[index]['title']
            assert ctl('metadata','artist')=='Votify'
            assert ctl('metadata','mpris:artUrl')==tracks[index]['cover']
            assert ctl('status')=='Playing'
        # Pause during lookup must survive the arrival of a stream URL.
        (root/'hold').touch()
        sock.sendall((json.dumps({'Queue':[tracks,0]})+'\n').encode())
        while not json.loads(reader.readline())['loading']:
            pass
        ctl('pause')
        state=json.loads(reader.readline())
        assert state['loading'] and state['paused'],state
        (root/'hold').unlink()
        while True:
            state=json.loads(reader.readline())
            if not state['loading']: break
        assert state['paused'] and ctl('status')=='Paused',state
        ctl('play')
        wait_for(0)
        ctl('volume','0.37')
        time.sleep(.2)
        volume=(root/'volume.txt').read_text().split()
        assert volume[:2]==['set-volume','--pid'] and int(volume[2])>0 and volume[3]=='37%',volume
        assert abs(float(ctl('volume'))-.37)<.01
        ctl('pause')
        time.sleep(.15)
        assert ctl('status')=='Paused'
        ctl('play')
        ctl('position','10')
        time.sleep(.2)
        assert 9.9<=float(ctl('position'))<=11
        ctl('next')
        wait_for(1)
        ctl('previous')
        wait_for(0)
        # A delayed failure must not silently advance to another recording.
        (root/'fail').touch()
        sock.sendall((json.dumps({'Queue':[tracks,0]})+'\n').encode())
        while True:
            state=json.loads(reader.readline())
            if state['error']: break
            assert state['track']['id']=='0'
        assert state['track']['id']=='0' and state['paused']
        assert ctl('status')=='Stopped'
        (root/'fail').unlink()
        sock.sendall(b'"Toggle"\n')
        wait_for(0)
        ctl('stop')
        while json.loads(reader.readline())['track'] is not None:
            pass
        # Use a volume change as a barrier after a stale Next command.
        sock.sendall(b'"Next"\n{"Volume":42}\n')
        while True:
            state=json.loads(reader.readline())
            assert state['track'] is None,state
            if state['volume']==42: break
        sock.sendall((json.dumps({'Queue':[tracks,0]})+'\n').encode())
        wait_for(0)
        reader.close()
        sock.close()
        time.sleep(.55)
        assert ctl('status')=='Playing'
        helper=pathlib.Path(__file__).resolve().parents[2]/'stop_playback.py'
        subprocess.run(['python3','-I',helper],env=env,check=True,timeout=3)
        assert proc.wait(timeout=5)==0
        print('MPRIS OK')
    finally:
        if proc.poll() is None: proc.kill()
