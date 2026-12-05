# Troubleshooting

## Startup

On Windows, Nexo records startup diagnostics in
`%LOCALAPPDATA%\es.egdev.nexo\logs\startup.log`. Paste that path into File
Explorer to find it. If startup fails, the error dialog also points to this file.
The log includes the version, process ID, startup errors, and whether a launch
is handing off to a running instance (with its process ID when available).

Each line begins with Unix time in seconds and milliseconds, for example
`[42.123 UTC]`. The log retains recent complete lines when it approaches 256 KiB;
individual exceptionally long messages are truncated. Logging is best-effort,
so a permissions or storage problem can prevent the file from being written.
On non-Windows systems the equivalent path is under the system temporary directory.

## Private catalog sources

Go to **Settings › Sources** to see a source's last check, the date of the copy in use and
any warnings. Use **Check all**, or for a source whose key has not changed, open its row with
**Review** and choose **Check again**. A failed check never replaces the last verified copy. If there is no verified copy, the
source cannot supply apps.

| State | What to check |
| --- | --- |
| **Verified** | The signature and catalog passed. If an app is missing, look for a duplicate or platform warning. The official catalog takes priority, then earlier private sources. |
| **Not checked** | Check the source to obtain a verified copy. This can happen when its saved copy is missing before the first check. |
| **Offline** / **Unreachable** | Confirm that the HTTPS address is reachable directly, without redirects, or that the file is on a local disk. The signature must be at the same address plus `.sig` or beside the catalog file. **Offline** keeps using the saved copy; **Unreachable** has no copy. |
| **Key changed** | Ask the author to confirm the new public key over a separate channel, not on the catalog website. In **Review**, enter it and compare both key IDs before choosing **Replace key**. If the change is unexpected, keep the old copy or remove the source; never accept an unconfirmed key. |
| **Invalid signature** | Check that the catalog and its `.sig` are the same signed pair and that the key is correct. If the author was publishing the files, wait for both, then check again. |
| **Invalid catalog** | The author must fix the first reported error and sign again. If the timestamp is more than 24 hours ahead, also check this device's clock. |
| **Older catalog rejected** | The author should serve a catalog at least as recent as the copy in use. If the pinned copy's date is known to be wrong, remove the source and add it again after verifying the key and date. |

Private apps are open-only. Install them outside Nexo; on Windows, Nexo needs a matching catalog
detection entry to offer Open for an app that is not connected. Missing artwork falls back to the
icon or an initial and is checked again on later refreshes. Removing the source deletes its verified
copy and removes its catalog entries from Nexo, not the installed executables or linked local apps.
