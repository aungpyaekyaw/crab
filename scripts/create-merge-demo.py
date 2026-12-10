#!/usr/bin/env python3
"""Create a disposable, clean repository ready for a two-file merge conflict."""
import os
from pathlib import Path
import subprocess
import sys

repo = Path(sys.argv[1] if len(sys.argv) > 1 else "target/merge-conflict-demo").resolve()
repo.mkdir(parents=True, exist_ok=False)  # Never replace an existing repository.
env = {**os.environ, "GIT_AUTHOR_NAME": "Tiny Editor Demo", "GIT_COMMITTER_NAME": "Tiny Editor Demo",
       "GIT_AUTHOR_EMAIL": "demo@example.test", "GIT_COMMITTER_EMAIL": "demo@example.test"}


def git(*args):
    return subprocess.check_output(["git", "-C", str(repo), *args], env=env, stderr=subprocess.STDOUT).decode().strip()


def write(name, text):
    (repo / name).write_text(text, encoding="utf-8")


git("init", "--initial-branch=main", "--template=")
for key, value in [("user.name", "Tiny Editor Demo"), ("user.email", "demo@example.test"),
                   ("commit.gpgsign", "false"), ("core.hooksPath", "")]:
    git("config", key, value)
write("greeting.rs", 'fn main() {\n    println!("Welcome to Tiny Editor");\n}\n')
write("settings.toml", '[editor]\ntheme = "default"\nfont_size = 14\n')
git("add", ".")
git("commit", "-m", "Shared starting point")
git("checkout", "-b", "feat/feat-1")
write("greeting.rs", 'fn main() {\n    println!("Hello from the feature branch");\n}\n')
write("settings.toml", '[editor]\ntheme = "purple"\nfont_size = 14\n')
write("feature-notes.txt", "This file merges automatically.\n")
git("add", ".")
git("commit", "-m", "Feature greeting and purple theme")
git("branch", "feat/feat-2")
incoming = git("rev-parse", "HEAD")
git("checkout", "main")
write("greeting.rs", 'fn main() {\n    println!("Hello from main");\n}\n')
write("settings.toml", '[editor]\ntheme = "green"\nfont_size = 14\n')
git("commit", "-am", "Main greeting and green theme")
assert git("rev-parse", "feat/feat-1") == git("rev-parse", "feat/feat-2") == incoming
assert not git("status", "--porcelain")
assert git("branch", "--show-current") == "main"
print(f"Created {repo}\nOpen it in Tiny Editor, select Git Log, then right-click the Feature commit.\nBoth branch submenus can merge into main and produce conflicts in greeting.rs and settings.toml.")
