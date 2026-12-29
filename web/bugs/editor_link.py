"""Write a private Windows shortcut and print only the SQL for its D1 verifier."""
from argparse import ArgumentParser
from hashlib import sha256
import os
from pathlib import Path
import secrets


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("shortcut", type=Path, help="New .url file in a private folder outside the repository")
    args = parser.parse_args()
    path = args.shortcut.resolve()
    if path.suffix.lower() != ".url" or path.is_relative_to(Path(__file__).resolve().parents[2]):
        parser.error("Choose a private .url path outside the repository.")
    token = secrets.token_hex(48)
    with os.fdopen(os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "w",
                   encoding="ascii", newline="\r\n") as shortcut:
        shortcut.write("[InternetShortcut]\nURL=https://icewing.net/bugs#superbugfixes-" + token + "\n")
    digest = sha256(token.encode("ascii")).hexdigest()
    print(f"INSERT INTO editor_access (id, digest) VALUES (1, X'{digest}') "
          "ON CONFLICT(id) DO UPDATE SET digest = excluded.digest")


if __name__ == "__main__":
    main()
