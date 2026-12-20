"""Runs the 3.x Google Drive code against the fake Google of ss-cloud-testkit.

Usage (from `cargo xtask cloud-parity`, never by hand):

    python -B parity_gdrive.py <repo_root> <user_site> <sandbox_dir> \
        <local_profile_dir> <profile_name> <upload_url> <upload_token> \
        <list_url> <list_token>

Both servers run inside xtask on 127.0.0.1 and keep everything in memory.
The 3.x GoogleDriveManager uploads <local_profile_dir> to the first one
(the "3.x" Drive) and lists the second one (the "4.0" Drive, already filled
by 4.0). The Drive service is built from the discovery document bundled
with googleapiclient, with its rootUrl moved to the fake server, and a
ready-made access token: no Google account, no token file, no OAuth. Any
connection to a host other than 127.0.0.1 is refused.
The app-data folder of 3.x is redirected into <sandbox_dir>.
It prints one JSON object with the results.
"""

import json
import logging
import os
import site
import socket
import sys
import types


def only_local_hosts():
    """Refuses every connection that is not to 127.0.0.1: the parity check
    must never reach the real Google, whatever googleapiclient does."""
    real = socket.getaddrinfo

    def guarded(host, *args, **kwargs):
        if host not in ("127.0.0.1", "localhost"):
            raise OSError(f"parity_gdrive: refused connection to {host!r}")
        return real(host, *args, **kwargs)

    socket.getaddrinfo = guarded


def drive_service(url, token):
    """The Drive v3 service from the discovery document bundled with
    googleapiclient, with every address (API, upload, batch) on `url`."""
    from googleapiclient.discovery import build_from_document
    from googleapiclient.discovery_cache import get_static_doc
    from google.oauth2.credentials import Credentials

    document = json.loads(get_static_doc("drive", "v3"))
    document["rootUrl"] = url.rstrip("/") + "/"
    document.pop("mtlsRootUrl", None)
    return build_from_document(document, credentials=Credentials(token=token))


def main():
    (repo, user_site, sandbox, local_dir, profile, upload_url, upload_token,
     list_url, list_token) = sys.argv[1:10]
    for url in (upload_url, list_url):
        if not url.startswith("http://127.0.0.1:"):
            sys.exit(f"parity_gdrive: refusing a server that is not local: {url!r}")
    os.environ["NO_PROXY"] = "127.0.0.1"
    only_local_hosts()
    site.addsitedir(user_site)
    sys.path.insert(0, repo)
    i18n = types.ModuleType("common.i18n")
    i18n.tr = lambda text, *args: text.format(*args) if args else text
    sys.modules["common.i18n"] = i18n
    logging.basicConfig(level=logging.WARNING, stream=sys.stderr)

    import cloud_utils.google_drive_manager as gdm

    # Never the real app-data folder (3.x creates it and looks for tokens).
    gdm.get_app_data_folder = lambda: sandbox

    out = {}
    manager = gdm.GoogleDriveManager()
    manager.service = drive_service(upload_url, upload_token)
    manager.app_folder_id = manager.create_app_folder()
    manager.is_connected = manager.app_folder_id is not None
    out["upload_connect"] = manager.is_connected
    out["upload"] = manager.upload_backup(local_dir, profile) if manager.is_connected else None

    reader = gdm.GoogleDriveManager()
    reader.service = drive_service(list_url, list_token)
    reader.app_folder_id = reader.create_app_folder()
    reader.is_connected = reader.app_folder_id is not None
    out["list"] = [
        {"name": b["name"], "file_count": b["file_count"], "size": b["size"]}
        for b in reader.list_cloud_backups()
    ]
    print(json.dumps(out, default=str))


if __name__ == "__main__":
    main()
