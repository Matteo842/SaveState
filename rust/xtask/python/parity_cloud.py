"""Runs the 3.x WebDAV and FTP providers against local test servers.

Usage (from `cargo xtask cloud-parity`, never by hand):

    python -B parity_cloud.py <repo_root> <user_site> <local_profile_dir> \
        <profile_name> <webdav_url> <ftp_port>

The servers run inside xtask on 127.0.0.1 and serve folders under
rust/target/cloud-parity/; this script only talks to them and reads
<local_profile_dir>. It prints one JSON object with the results of the two
uploads. It never reads cloud_settings.json and never uses a password.
"""

import json
import logging
import site
import sys
import types


def main():
    repo, user_site, local_dir, profile, webdav_url, ftp_port = sys.argv[1:7]
    for url in (webdav_url,):
        if not url.startswith("http://127.0.0.1:"):
            sys.exit(f"parity_cloud: refusing a server that is not local: {url!r}")
    site.addsitedir(user_site)
    sys.path.insert(0, repo)
    # common.i18n pulls in the GUI; the providers only need tr().
    i18n = types.ModuleType("common.i18n")
    i18n.tr = lambda text, *args: text.format(*args) if args else text
    sys.modules["common.i18n"] = i18n
    logging.basicConfig(level=logging.WARNING, stream=sys.stderr)

    from cloud_utils.webdav_provider import WebDAVProvider
    from cloud_utils.ftp_provider import FTPProvider

    out = {}
    webdav = WebDAVProvider()
    ok = webdav.connect(url=webdav_url, username=None, password=None, verify_ssl=True)
    out["webdav_connect"] = ok
    out["webdav_upload"] = webdav.upload_backup(local_dir, profile) if ok else None

    ftp = FTPProvider()
    ok = ftp.connect(
        host="127.0.0.1",
        port=int(ftp_port),
        username="anonymous",
        password="",
        use_tls=False,
        passive_mode=True,
        base_path="/",
    )
    out["ftp_connect"] = ok
    out["ftp_upload"] = ftp.upload_backup(local_dir, profile) if ok else None
    ftp.disconnect()
    print(json.dumps(out, default=str))


if __name__ == "__main__":
    main()
