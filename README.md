# Lucky Draw (Rust + React)

Standalone year-end Lucky Draw application built as a Rust Cargo workspace with an embedded React SPA:

- **Backend:** Rust (`axum`, `tokio`, realtime SSE, `rusqlite` bundled SQLite WAL, `postgres`, `tiberius` MSSQL, `calamine` + `rust_xlsxwriter`).
- **Frontend:** React 19 + TypeScript + Vite 7 + Ant Design 6 + Tailwind CSS 4, embedded directly into the `ld-api` binary.
- **Fairness & Randomness:** Commit–Reveal HMAC-SHA256 hash chain, unbiased 64-bit rejection sampling, prefix-sum binary search, OS CSPRNG Fisher–Yates shuffled ticket numbers, and Monte Carlo Chi-Square simulation.
- **Excel Import:** Reads ticket counts directly from Excel, supports cloning participants from a previous session, and recognizes optional `x`-marked flag columns for **Business Trip**, **Maternity Leave**, and **Remote** employees.
- **Live Controls:**
  - Admin-only toggle to temporarily exclude maternity-leave and remote employees during in-party draws and restore them afterward.
  - Business-trip winners remain eligible, display an active indicator on both Stage LED and MC Remote, and have the void-absent action disabled (enforced on both UI and backend).
  - Deleting or finishing a session requires re-entering the Admin password.
  - One-tap auto-stop draw on MC Remote with a confirmation dialog before starting.

## Architecture

- `crates/ld-core`: shuffled ticket assignment, draw algorithm, Monte Carlo simulation, and Excel import/export.
- `crates/ld-store`: SQLite (bundled), PostgreSQL, and Microsoft SQL Server storage backends (`ld_branches`, `ld_draw_sessions`, `ld_participants`, `ld_rounds`, `ld_users`, `ld_auth_sessions`) with Flyway-style `refinery` migrations under `migrations/{sqlite,postgres,mssql}/` (currently at **V2**; existing V1 databases auto-migrate on startup).
- `crates/ld-api`: HTTP/JSON API, SSE broadcast hub, and embedded static SPA server.
- `web/`: React UI (bilingual Vietnamese / Traditional Chinese support; bilingual Stage LED view).

## Quick Start (Single Binary)

```powershell
cd web
npm install
npm run build
cd ..
cargo run --release --bin ld-api
```

By default, the server listens on `http://0.0.0.0:8899` and stores SQLite data at `data/lucky-draw.db`.

## Build & Deploy on Windows Server (`.bat`)

- Run [build-release.bat](build-release.bat) to build the React frontend, compile the release `ld-api.exe`, and package everything under `dist\lucky-draw-win\`.
- Copy `dist\lucky-draw-win\` to your Windows Server:
  - *(Optional)* Rename `.env.example` to `.env` to pin the port or database backend.
  - Run `start.bat` to launch in the foreground (prints Local and LAN URLs).
  - Right-click `install-service.bat` -> **Run as administrator** to open TCP port `8899` in Windows Firewall and register a background auto-start service (`NSSM` if installed, otherwise a `SYSTEM` Scheduled Task).
  - To update an existing server: copy the new binary as `ld-api.new.exe` next to `update-server.bat`, then run `update-server.bat` as Administrator (stops service, backs up `ld-api.exe.bak`, swaps binary while keeping `data\`, restarts, and auto-rolls back if `/health` fails).
  - When running behind IIS reverse proxy, use `scripts/web.config.example` (disables response buffering/compression so Stage LED receives realtime SSE events).
  - Run `uninstall-service.bat` as Administrator to remove the service and firewall rule (keeps `data\`).

## Deploy with Docker

On Windows you can use the interactive menu in [deploy-docker.bat](deploy-docker.bat), or run Docker Compose directly:

- **SQLite (default):**
  ```bash
  docker compose up -d --build
  ```
- **With PostgreSQL 16:**
  ```bash
  LD_POSTGRES_URL=postgresql://ld:ld-change-me@postgres:5432/lucky_draw?sslmode=disable \
    docker compose --profile postgres up -d --build
  ```
- View logs: `docker compose logs -f ld-api`
- Stop containers (preserves volumes): `docker compose --profile postgres down`

## Build Linux Packages from Windows

Run [build-linux.bat](build-linux.bat) with Docker Desktop running on Windows. It generates two ready-to-deploy bundles:

1. `dist\lucky-draw-linux\` (for Linux servers **without** Docker):
   ```bash
   chmod +x *.sh ld-api
   ./start.sh                 # foreground test run
   sudo ./install-service.sh  # install systemd service + firewall + /health check
   ```
   Remove the service with `sudo ./uninstall-service.sh` (keeps `/opt/lucky-draw/data`).
2. `dist\lucky-draw-docker\` (for Linux servers **with** Docker):
   ```bash
   chmod +x load-and-run.sh
   ./load-and-run.sh
   ```

## Environment Variables

- `LD_BIND` (default `0.0.0.0:8899`)
- `LD_CONFIG_PATH` (default `data/lucky-draw.toml` — saves Setup Wizard database selection)
- `LD_DB_PATH` (default `data/lucky-draw.db` — pins SQLite)
- `LD_POSTGRES_URL` or `LD_DATABASE_URL` (pins PostgreSQL, e.g. `postgresql://postgres:Pass@127.0.0.1:5432/lucky_draw?sslmode=prefer`)
- Individual PostgreSQL fields: `LD_PG_HOST`, `LD_PG_PORT` (`5432`), `LD_PG_DATABASE`, `LD_PG_USER`, `LD_PG_PASSWORD`, `LD_PG_SSLMODE` (`prefer` | `require` | `disable`)
- `LD_MSSQL_URL` (pins Microsoft SQL Server, e.g. `mssql://sa:Pass@127.0.0.1:1433/LuckyDrawDB?encrypt=required&trust_cert=true`)
- Individual MSSQL fields: `LD_MSSQL_HOST`, `LD_MSSQL_PORT` (`1433`), `LD_MSSQL_DATABASE`, `LD_MSSQL_USER`, `LD_MSSQL_PASSWORD`, `LD_MSSQL_ENCRYPT` (`required` | `not_supported` | `off`), `LD_MSSQL_TRUST_CERT` (`true` | `false`)
- `LD_ADMIN_USERNAME` / `LD_ADMIN_PASSWORD` *(optional; if omitted, configure the database and create the admin account via `/setup` on first run)*

> **Note:** You can choose between **SQLite** (default), **PostgreSQL**, and **Microsoft SQL Server (MSSQL)** in the first-run Setup Wizard (includes a **Test Connection** button). PostgreSQL and MSSQL tables use the `ld_*` prefix to avoid colliding with existing schemas.

## Routes

- `/` — Admin console (manage branches & sessions, import Excel or clone participants, lock pool, toggle maternity/remote filter, view MC PIN, run simulation, export Excel)
- `/mc` or `/mc/{sessionId}` — Mobile-friendly MC Remote (Admin login or 6-digit session PIN)
- `/stage` or `/stage/{sessionId}` — Fullscreen Stage LED display (public, realtime SSE updates)
- `/lookup` — Employee self-service lookup for shuffled ticket numbers and winning odds by employee code
- `/setup` — First-run database & admin setup wizard
