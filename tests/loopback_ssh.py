"""Disposable OpenSSH client fixture. Run with asyncssh and a private scratch directory."""
import asyncio
import secrets
import sys
from pathlib import Path

import asyncssh


async def main():
    work = Path(sys.argv[1]).resolve()
    root = work / "ssh-root"
    root.mkdir(parents=True, exist_ok=True)
    password = secrets.token_hex(24)
    (work / "ssh-secret").write_text(password, encoding="ascii")
    key = asyncssh.generate_private_key("ssh-ed25519")
    host = asyncssh.generate_private_key("ssh-ed25519")
    key.write_private_key(work / "client-key")
    key.write_private_key(work / "protected-key", passphrase=password)
    ports = (56392, 56393)
    known = "".join(f"[127.0.0.1]:{p} {host.export_public_key().decode()}" for p in ports)
    (work / "known-hosts").write_text(known, encoding="ascii")
    (work / "ssh-config").write_text(
        f'Host gx-local-test\n  HostName 127.0.0.1\n  User gxqa\n  Port 56392\n'
        f'  IdentityFile "{work.as_posix()}/client-key"\n'
        f'Host 127.0.0.1 gx-local-test\n  IdentitiesOnly yes\n'
        f'  UserKnownHostsFile "{work.as_posix()}/known-hosts"\n'
        '  StrictHostKeyChecking yes\n  IdentityAgent none\n'
        f'Match user gxjump\n  IdentityFile "{work.as_posix()}/client-key"\n', encoding="utf8")

    class Server(asyncssh.SSHServer):
        def begin_auth(self, username):
            return True

        def password_auth_supported(self):
            return True

        def public_key_auth_supported(self):
            return True

        def validate_password(self, username, secret):
            return username == "gxqa" and secrets.compare_digest(secret, password)

        def validate_public_key(self, username, public_key):
            return username in ("gxqa","gxjump") and public_key == key.convert_to_public()

        def connection_requested(self, dest_host, dest_port, orig_host, orig_port):
            return dest_host == "127.0.0.1" and dest_port in (ports[0], 56397, 56398, 56399)

    async def command(process):
        if process.command == "echo GXBOARD_OK":
            process.stdout.write("GXBOARD_OK\n")
            process.exit(0)
        else:
            process.exit(126)

    servers = [await asyncssh.create_server(
        Server, "127.0.0.1", port, server_host_keys=[host], process_factory=command,
        sftp_factory=lambda ch: asyncssh.SFTPServer(ch, chroot=str(root))) for port in ports]
    print("SSH fixture listening", ports, flush=True)
    for _ in range(3600):
        if (work / "stop-ssh").exists():
            break
        await asyncio.sleep(1)
    for server in servers:
        server.close()
        await server.wait_closed()


if __name__ == "__main__":
    asyncio.run(main())
