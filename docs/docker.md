# Docker

Built on 2026-12-26 and 27 by `lane/docker`. This is the record of Docker, the half of the
roadmap's "Services" the HTTP client's lane left (`docs/http.md`): the Docker tool, Fleet's three
Docker run configurations, and the pack `docker` for Dockerfiles and Compose files. Keep it
current, in the form of `docs/http.md`.

## Sources

- **Fleet 1.48's own data** (`tools/fleet-probe/out/`, read in the main checkout): the actions
  `docker/new-tool` ("Opens a new Docker tool"), `docker/jump-to-tool` ("Opens the Docker tool
  if hidden and moves the application focus there") and `docker/item-context-menu/delete`; the
  run.json types `docker-build` (`file`, `buildOptions`), `docker-run` (`imageIdOrName`,
  `runOptions`) and `docker-compose-up` (`files`, `services`, `upOptions`), named "Docker
  Build", "Docker Run" and "Docker Compose Up"; the setting `docker.executable.path` ("Path to
  Docker CLI executable file."). Fleet's `intellij` keymap binds the delete to Shift+Delete
  (macOS Cmd+Backspace and Cmd+Delete); its own keymap gives none of the three a chord. Its
  chooser lists "Docker" between Debugger Console and Empty Diff. The tool was not seen with a
  daemon, so its rows, words and menu are WEEP's.
- **The probes of the JetBrains IDEs** (`../jetbrains-probe`), for behaviour only: a tree of
  what the daemon holds, a container's log, a terminal in it, an inspection, run icons on a
  Dockerfile's `FROM` and a Compose file's services.
- **The `docker` command line** and its published JSON output (`--format '{{json .}}'`,
  `docker events`, `docker inspect`): Docker 29.10.2 and Compose 5.6.1 here.
- **The grammar** is `tree-sitter-containerfile` 0.9.2 (MIT, from crates.io, pinned). Its
  `parser.c` was made again from its `grammar.json` with the tree-sitter CLI and is the same file.

## Decisions

1. **Through the `docker` program, not the daemon's socket.** The program knows the user's
   context, host and credentials; WEEP holds none of it and needs no HTTP over a socket or a
   named pipe. It is Fleet's way too (`docker.executable.path`).
2. **`docker.executable.path` is read from the user's own settings alone.** It names a program
   WEEP runs; a workspace's `.weep/settings.json` with the key is not listened to.
3. **What a row's Stop ends.** Ending a `docker run` client leaves the container running when
   its first process has no handler for the signal, seen with `sleep`. So WEEP adds
   `--cidfile` to the line it starts and Stop calls `docker stop <id>`; a second Stop ends the
   client. The tab shows the line without the option. `docker compose up` stops its services at
   the signal, so it has only that on Linux and macOS; on Windows, where the client is killed,
   Stop calls `docker compose stop`.
4. **The daemon is looked at only while the tool is in view**, by one loop
   (`workspace/docker.rs`): the four lists read in parallel, then one `docker events` process
   whose lines wake it, a burst counted once. The tool hidden, closed, or behind another tab, the
   loop and the process end within a second. A daemon that is down is asked again every 5
   seconds; a missing program and a refused user only by Refresh or when the tool is shown again.
5. **A refusal says what to do.** Missing program, daemon not running, not a member of the
   `docker` group, and a member whose session began before the group was given ("Log in again to
   use Docker") are told apart. WEEP changes no group and no permission.
6. **Deleting asks, in Fleet's confirm dialog**, with what is lost: a running container is
   stopped first by its own signal, then removed, and its volumes stay; a project's containers
   and networks go (`docker compose down`), its volumes and images stay; an image goes by the
   one name the row shows, never by force; `bridge`, `host` and `none` cannot be deleted. What
   is run is decided before the question is shown. There is **no prune** and nothing works by a
   filter.
7. **An inspection is a read-only document whose file is the owner's alone** (mode 0600, in
   WEEP's cache) and goes with its tab, as an HTTP response's does: a container's environment
   often holds secrets. It shares that code (`Workspace::open_kept_text`).
8. **A shell is started by the program's place on WEEP's own `PATH`**: a terminal's `PATH`
   begins with the workspace's `node_modules/.bin`, which must not name the `docker` that runs.
9. **A Compose file is a language of its own**, `dockercompose` (VS Code's id), by file name
   alone; any other `.yaml` is not touched. The services' run icons come from a small tolerant
   reader in `weep-docker`, not from a YAML grammar.
10. **Delete and Shift+Delete are bound in the tool** whatever the keymap: in Fleet's own keymap
    Shift+Delete is `files/delete`, which from a tool deletes the active editor's file. Seen
    here before it was bound.

## Built

- **`crates/weep-docker`** (no gpui): `cli` (the program, time limits, the refusals in words),
  `model` (containers, images, volumes, networks, projects by Compose's labels), `tree` (the
  tool's rows), `act` (what each row offers and the calls it makes, the questions, logs, shell,
  inspect), `watch` (`docker events`), `stop` (decision 3), `files` (the run icons' places).
- **`crates/weep-run`'s `docker.rs`**: the three types as command lines, options split as a
  shell would; `Run::set_stopper`, which Stop asks before it ends the process.
- **The Docker tool**, `docker_tool.rs` and `workspace/docker.rs`: Compose Projects, Containers
  (those of no project), Images, Volumes and Networks, a group shown only when it holds
  something; the state as the icon's colour and the first word after the name; Start, Stop,
  Restart, Delete and Refresh over the tree; the row menu with these and Show Logs, Open Shell,
  Inspect, Copy ID (Copy Name for a volume or project). Enter or a double click folds, follows a
  container's logs, or inspects. Typing finds rows. Logs are a run tab, whose Stop ends the
  following and not the container.
- **The pack `docker`**: the rows `dockerfile` (with the grammar, the optional server
  `docker-langserver` and an install line on a click) and `dockercompose`; a run icon on a
  Dockerfile's first `FROM` (`docker-build`) and on a Compose file's `services:` line and each
  service (`docker-compose-up`), through `pack::file_places`.

## What makes the tool show

- `+` and Goto, its Tools and its Actions, list Docker only where a Dockerfile or a Compose file
  is in the workspace (`pack::LANGUAGE_TOOLS`, `pack::LANGUAGE_ACTIONS`). A key bound to
  `docker/new-tool` or `docker/jump-to-tool` works anywhere: the user asked.
- Nothing calls `docker` before the tool is shown or a row is started. A tool left open comes
  back with the workspace, as every tool does, and then looks at the daemon.
- A run icon starts nothing before a click. A cloned workspace's rows run only on one.

## Tested

- `cargo test -p weep-docker`: 23 unit tests; 4 live tests, which skip with a message unless
  `WEEP_TEST_DOCKER=1` and a daemon that lets the user in. They make an image from a static
  busybox (`WEEP_TEST_BUSYBOX`, else one on `PATH`), download nothing, name everything
  `weep-test-<pid>-...` with the label `cc.weep.test=1` and remove it by that.
- `weep-run`, `weep-lang`, `weep-syntax` (`tests/docker.rs`), `weep-settings` and `weep` hold the
  rest: the command lines, the stopper, the names a row matches, the colours, rule 4, the icons,
  when the loop looks again, the inspection's file name.

## Seen

On Linux with `xprobe.py` (displays 660 to 662), 2026-12-27, against a real daemon: the tree with
a Compose project; the row menu; Stop with "stopping…" and the state after it; logs in a run tab;
a shell in a container; an inspection; the delete dialogs of a container, a project and a volume,
cancelled and confirmed; the `docker events` process gone when the panel was hidden and back when
it was shown; the run icons; `docker-build`, `docker-run` and `docker-compose-up` run, and Stop on
the last two ending the container; a Dockerfile's colours; `docker-langserver` 0.15.0's
problems and completion; the refusals "Log in again to use Docker" and "Docker is not installed";
a folder without Docker files offering no tool. The tree, a delete and the run tab in the tui skin
too.

Tested and not seen: a daemon that is down, a paused, restarting or unhealthy container, an act
Docker refuses, a wrong `docker.executable.path`, a `docker-build` with BuildKit (the screens used
the older builder, which leaves no build cache behind).

## Left

- macOS: not run. Windows: run 2026-12-28 (`docs/platform-checks.md`, "Docker").
- Closing a shell's tab leaves the shell process in the container until it exits or the container
  stops: `docker exec` does not end it.
- WEEP killed outright (not quit) leaves a followed log's client running until its next line.
- `docker build` and `docker compose up` print their progress on standard error. Its known lines
  are painted as output (`weep_run::docker::is_progress`); the rest stays red: the errors, and a
  container's own standard error.
- A Compose file has the YAML pack's grammar and server, so the Docker pack needs that pack:
  with `yaml` disabled it is refused with the reason, and the Docker tool goes with it.
- Fleet has the tool open more than once; here `docker/new-tool` shows the one there is.

## Out, and why

- **Prune, and any act by a filter** (decision 6).
- **Registries, pull, push and login**: the terminal's.
- **Fleet's `docker/create-workspace`, `ai/open-workspace-in-docker`** and a container's files
  (`ff.dockerFsViewEnabled`): remote workspaces, out of WEEP's scope.
- **Debugging in a container**: a Docker row is refused in words.
- **Contexts and remote hosts as rows**: the `docker` program's own current context is used.

## For the owner

1. The tool opens on the right, by the Database tool (an estimate); the IDEs have theirs below.
2. Should deleting a project offer its volumes too (`down --volumes`)? It keeps them now.
