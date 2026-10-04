{ inputs, ... }:
{
  perSystem =
    {
      pkgs,
      lib,
      self',
      ...
    }:
    let
      # L'ancien notifieur bash est conservé tant que `checks.ntfy-parity`
      # existe : il est l'oracle du binaire. Les deux partiront ensemble, une
      # fois quelques cycles confirmés (cf. docs/homelab-tools-plan.md § N1).
      legacyPushNtfy = import ../../monitoring/lib/_ntfy.nix { inherit pkgs; };

      # Stub HTTP sans dépendance : enregistre pour chaque POST une ligne
      # canonique (chemin + valeurs d'en-tête en hexadécimal latin-1, donc
      # octet pour octet, UTF-8 compris) et le corps brut.
      parityStub = pkgs.writeText "ntfy-parity-stub.py" ''
        import http.server
        import os
        import sys
        import threading

        outdir = sys.argv[1]
        status = int(sys.argv[2])
        count = 0
        lock = threading.Lock()

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def do_POST(self):
                global count
                length = int(self.headers.get("Content-Length", 0))
                body = self.rfile.read(length)
                with lock:
                    index = count
                    count += 1
                lines = [self.path]
                for name in ["actions", "click", "priority", "tags", "title"]:
                    value = self.headers.get(name)
                    if value is not None:
                        lines.append(name + " " + value.encode("latin-1").hex())
                with open(os.path.join(outdir, "req-%d.meta" % index), "w") as handle:
                    handle.write("\n".join(lines) + "\n")
                with open(os.path.join(outdir, "req-%d.body" % index), "wb") as handle:
                    handle.write(body)
                self.send_response(status)
                self.send_header("Content-Length", "0")
                self.end_headers()

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        with open(os.path.join(outdir, "port"), "w") as handle:
            handle.write(str(server.server_address[1]))
        server.serve_forever()
      '';

      # Compare l'ancien bash et le nouveau binaire sur deux scénarios :
      # livraison immédiate (chemin/corps/en-têtes identiques) et échec HTTP
      # (messages spoolés octet pour octet). Même entrée des deux côtés, y
      # compris un titre emoji/tiret long et des actions.
      parity = pkgs.writeShellScript "ntfy-parity" ''
        set -eu

        stub=${parityStub}
        legacy=${legacyPushNtfy}
        tool=${self'.packages.homelab-tools}/bin/homelab-tools
        bash_bin=${pkgs.bash}/bin/bash

        work="$TMPDIR/ntfy-parity"
        rm -rf "$work"
        mkdir -p "$work"

        start_stub() {
          mkdir -p "$1"
          # stdout redirigé : sinon le python de fond retient le tube de la
          # substitution de commande et `$(start_stub …)` ne rend jamais.
          python3 "$stub" "$1" "$2" >"$1/stub.log" 2>&1 &
          echo $!
          for _ in $(seq 1 100); do
            [ -s "$1/port" ] && return 0
            sleep 0.05
          done
          echo "stub HTTP non démarré dans $1" >&2
          return 1
        }

        export BODY='corps 🎼
        ligne 2'
        export TITLE='🔥 cf-ddns — échec'
        export TAGS='rotating_light,floppy_disk'
        export LEGACY="$legacy"
        export NTFY_CLICK="https://home.hyper.logikdev.fr"
        export NTFY_ACTIONS="view, Grafana, https://grafana.hyper.logikdev.fr"
        # Seul le binaire Rust lit ce réglage ; sans lui, 8 s de backoff par
        # scénario. Le bash garde son propre schedule, c'est l'oracle.
        export NTFY_ATTEMPT_DELAYS="0 0 0 0"

        run_bash() { # $1 url, $2 spool
          NTFY_URL="$1" NTFY_SPOOL_DIR="$2" "$bash_bin" -c \
            '. "$LEGACY"; printf "%s" "$BODY" | push_ntfy service-failure "$TITLE" "$TAGS" high'
        }

        run_rust() { # $1 url, $2 spool
          printf '%s' "$BODY" | NTFY_URL="$1" NTFY_SPOOL_DIR="$2" \
            "$tool" ntfy publish --topic service-failure --title "$TITLE" --tags "$TAGS" --priority high
        }

        # --- scénario 1 : 200, comparaison de la requête ---
        bash_dir="$work/s1-bash"
        rust_dir="$work/s1-rust"
        mkdir -p "$bash_dir/spool" "$rust_dir/spool"
        bash_pid=$(start_stub "$bash_dir/capture" 200)
        rust_pid=$(start_stub "$rust_dir/capture" 200)
        run_bash "http://127.0.0.1:$(cat "$bash_dir/capture/port")" "$bash_dir/spool"
        run_rust "http://127.0.0.1:$(cat "$rust_dir/capture/port")" "$rust_dir/spool"
        kill "$bash_pid" "$rust_pid" 2>/dev/null || true

        diff -u "$bash_dir/capture/req-0.meta" "$rust_dir/capture/req-0.meta"
        cmp "$bash_dir/capture/req-0.body" "$rust_dir/capture/req-0.body"
        test -z "$(find "$bash_dir/spool" -name '*.msg' -print -quit)"
        test -z "$(find "$rust_dir/spool" -name '*.msg' -print -quit)"

        # --- scénario 2 : 503, comparaison du spool octet pour octet ---
        bash_dir="$work/s2-bash"
        rust_dir="$work/s2-rust"
        mkdir -p "$bash_dir/spool" "$rust_dir/spool"
        bash_pid=$(start_stub "$bash_dir/capture" 503)
        rust_pid=$(start_stub "$rust_dir/capture" 503)
        run_bash "http://127.0.0.1:$(cat "$bash_dir/capture/port")" "$bash_dir/spool"
        run_rust "http://127.0.0.1:$(cat "$rust_dir/capture/port")" "$rust_dir/spool"
        kill "$bash_pid" "$rust_pid" 2>/dev/null || true

        bash_msg=$(find "$bash_dir/spool" -name '*.msg' -print -quit)
        rust_msg=$(find "$rust_dir/spool" -name '*.msg' -print -quit)
        test -n "$bash_msg"
        test -n "$rust_msg"
        cmp "$bash_msg" "$rust_msg"
      '';
    in
    {
      packages.homelab-tools = pkgs.rustPlatform.buildRustPackage {
        pname = "homelab-tools";
        version = "0.1.0";
        # Scope le src au seul crate : sinon toute modif d'un .nix du repo
        # change le hash et relance une compilation complète. `tests` est
        # inclus, sinon `cargo test` (doCheck) ne verrait aucun test.
        src = lib.fileset.toSource {
          root = ./.;
          fileset = lib.fileset.unions [
            ./Cargo.toml
            ./Cargo.lock
            ./src
            ./tests
          ];
        };
        cargoLock.lockFile = ./Cargo.lock;
      };

      # `nix flake check` ne construit que `checks`, jamais `packages` :
      # sans cette ligne, les `cargo test` ne partiraient qu'au déploiement.
      checks.homelab-tools = self'.packages.homelab-tools;

      # Parité bash ↔ Rust, rejouée à chaque `nix flake check` : c'est le
      # garde-fou d'un risque « perte silencieuse d'alertes ». Retiré en même
      # temps que `_ntfy.nix` après quelques cycles confirmés.
      checks.ntfy-parity =
        pkgs.runCommand "ntfy-parity"
          {
            nativeBuildInputs = with pkgs; [
              bash
              coreutils
              curl
              diffutils
              findutils
              python3
            ];
          }
          ''
            ${parity}
            mkdir -p "$out"
            echo "parité bash ↔ Rust vérifiée" > "$out/result"
          '';
    };

  flake.modules.nixos.homelab-tools =
    { pkgs, ... }:
    {
      environment.systemPackages = [
        inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.homelab-tools
      ];
    };
}
