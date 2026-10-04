# MON-11 — un client MQTT qui décroche doit être visible.
#
# L'angle mort qu'on a payé : `notify.services` surveille l'*unité* mosquitto,
# qui n'a jamais échoué, pendant que Home Assistant disparaissait du courtier
# pendant 2,5 jours (P0-9). Le courtier était vert, le service aussi, et tout
# le Zigbee était muet. Rien dans la supervision ne regardait les **clients**.
#
# Le signal est pris côté hôte, avec `ss` : pas de compte MQTT dédié, pas d'ACL
# `$SYS` à ouvrir, pas de mot de passe à faire circuler. Un client est identifié
# par son **unité systemd**, obtenue via pid → /proc/<pid>/cgroup — et pas par
# le nom de processus, qui ne discrimine rien ici : `ss` rapporte `MainThread`
# pour zigbee2mqtt et `.rankoder-wrapp` pour rankoder (vérifié).
#
# La liste des clients attendus est délibérément courte et explicite plutôt que
# déduite des connexions observées : c'est une *absence* qu'on veut détecter, et
# on ne détecte pas une absence à partir de ce qui est présent.
_: {
  flake.modules.nixos.mqtt-clients =
    { lib, pkgs, ... }:
    let
      # La VM Home Assistant n'y figure pas et n'y figurera jamais : elle a été
      # arrêtée le 2026-09-29, et c'est l'instance **native** qui tient désormais
      # le courtier — ajoutée ici le même jour, dès que son intégration MQTT a
      # été créée.
      #
      # C'est précisément pour cette ligne que le module existe. Le natif porte
      # maintenant tout le Zigbee et les trois automatisations rankoder ; un
      # décrochage silencieux coûterait exactement ce qu'a coûté P0-9 — 2,5 jours
      # de domotique muette sans qu'une seule alerte ne parte, parce que la
      # supervision regardait l'unité du courtier et jamais ses clients.
      expected = [
        "home-assistant.service"
        "zigbee2mqtt.service"
        "rankoder.service"
      ];

      # Packaging d'un script nu : `writers.writeNuBin` (interpréteur
      # `nu --no-config-file`, pas de `runtimeInputs`) ; les dépendances se
      # posent par makeWrapper. Le `.nu` vit sous lib/ pour que nufmt le
      # formate via `nix fmt`.
      mqttSurvey = pkgs.writers.writeNuBin "mqtt-clients" {
        makeWrapperArgs = [
          "--prefix"
          "PATH"
          ":"
          (lib.makeBinPath [
            pkgs.coreutils
            pkgs.iproute2
          ])
        ];
      } (builtins.readFile ./lib/mqtt-clients.nu);
    in
    {
      systemd.services.mqtt-monitor = {
        description = "Export connected MQTT client presence for Prometheus";
        # La liste des clients attendus est injectée dans le script nu, qui
        # reste ainsi un fichier statique testable.
        environment.MQTT_EXPECTED_UNITS = lib.concatStringsSep " " expected;
        serviceConfig = {
          Type = "oneshot";
          ExecStart = "${mqttSurvey}/bin/mqtt-clients";

          ProtectSystem = "strict";
          ReadWritePaths = [ "/var/lib/node-exporter-textfile" ];
          ProtectHome = true;
          ProtectKernelTunables = true;
          ProtectKernelModules = true;
          PrivateTmp = true;
          NoNewPrivileges = true;
          # PrivateNetwork est volontairement absent : il faut voir les sockets
          # de l'hôte. AF_NETLINK parce que c'est par là que `ss` les lit.
          RestrictAddressFamilies = [
            "AF_UNIX"
            "AF_NETLINK"
          ];
          RestrictNamespaces = true;
          RestrictRealtime = true;
          MemoryDenyWriteExecute = true;
          LockPersonality = true;
          SystemCallArchitectures = "native";
          # Pas de ProtectProc : lire /proc/<pid>/cgroup des *autres* services
          # est précisément le mécanisme d'identification.
        };
      };

      systemd.timers.mqtt-monitor = {
        wantedBy = [ "timers.target" ];
        timerConfig = {
          OnCalendar = "*:0/2";
          RandomizedDelaySec = "20s";
          Persistent = true;
        };
      };

      # Met aussi l'unité dans l'`unit-include` de node_exporter (node.nix fait
      # l'union avec notify.services), donc un relevé en échec est lui-même
      # rattrapé par SystemdUnitFailed.
      notify.services = [ "mqtt-monitor" ];
    };
}
