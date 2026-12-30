"""Stop an existing RIZE stream without starting the player or using the network."""
import os
import socket

with socket.socket(socket.AF_UNIX) as player:
    player.settimeout(1)
    try:
        player.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "votify-dock.sock"))
        # Read the initial snapshot so the service can finish its first write.
        with player.makefile("rb") as states:
            if states.readline():
                player.sendall(b'"Stop"\n')
    except (FileNotFoundError, ConnectionRefusedError, TimeoutError, BrokenPipeError):
        pass
