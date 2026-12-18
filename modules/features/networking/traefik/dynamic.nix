_:
let
  dynamicModule =
    {
      lib,
      config,
      ...
    }:
    let
      cfg = config.traefik.services;
      host = config.networking.hostName;
      domain = config.constants.domain;
    in
    {
      config = {
        services.traefik.dynamicConfigOptions = {
          # middlewares
          http.middlewares.authelia.forwardAuth = {
            address = "http://localhost:9091/api/authz/forward-auth";
            # `trustForwardHeader` est volontairement omis (défaut Traefik =
            # false) : Traefik doit toujours réécrire les en-têtes
            # X-Forwarded-* avec l'adresse réelle de la connexion. Sinon un
            # attaquant WAN peut forger `X-Forwarded-For: 192.168.10.1` et
            # obtenir la politique `one_factor` d'Authelia au lieu de
            # `two_factor`.
            # `Remote-Name` est volontairement absent : c'est le nom affiché
            # (UTF-8, « Cédric Maunier »). Un backend strict (tiny_http) rejette
            # les valeurs d'en-tête non-ASCII et ferme la connexion sans
            # réponse → 502 « Bad Gateway » de Traefik, sans log d'erreur.
            # Aucun backend ne lit Remote-Name (seul paperless lit Remote-User).
            authResponseHeaders = "Remote-User,Remote-Groups,Remote-Email";
          };

          # Remove any client-supplied Remote-* header BEFORE forwardAuth runs,
          # so only Authelia can set them. Without this, the access_control
          # LAN/Tailscale bypass returns 200 without setting Remote-User, and a
          # forged header would pass straight through to header-trusting
          # backends (paperless SSO) → instant admin impersonation. Empty value
          # = delete the header in traefik. Applied to every authelia router.
          http.middlewares.stripAuthHeaders.headers.customRequestHeaders = {
            Remote-User = "";
            Remote-Groups = "";
            Remote-Email = "";
            Remote-Name = "";
          };

          # Security headers applied to every router (see routers below).
          # HSTS is safe here: every vhost is HTTPS-only via traefik. preload
          # is left off (it's an irreversible commitment to the browser list).
          http.middlewares.secureHeaders.headers = {
            stsSeconds = 31536000;
            stsIncludeSubdomains = true;
            stsPreload = false;
            contentTypeNosniff = true;
            customFrameOptionsValue = "SAMEORIGIN";
            referrerPolicy = "strict-origin-when-cross-origin";
          };

          # Per-source-IP rate limit to blunt brute-force / scraping. Generous
          # so it doesn't hurt media streaming / immich sync; bump if needed.
          # 2026-10-09 : l'UI n8n 2.x sert ~1050 assets (JS/CSS) ; un
          # chargement à froid (cache vidé, hard reload) dépasse le burst et
          # l'appli reste noire (imports dynamiques en échec, retries en
          # boucle). `average` inchangé (150 req/s soutenus restent bornés).
          http.middlewares.ratelimit.rateLimit = {
            average = 150;
            burst = 1500;
          };

          # Hardened TLS: options.default is applied automatically to all
          # routers. TLS 1.3 ciphers are negotiated automatically; the list
          # below only constrains the TLS 1.2 fallback.
          tls.options.default = {
            minVersion = "VersionTLS12";
            sniStrict = false;
            cipherSuites = [
              "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256"
              "TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256"
              "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384"
              "TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384"
              "TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256"
              "TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256"
            ];
          };

          # transport for backends with self-signed certs (e.g. UniFi)
          http.serversTransports.insecure.insecureSkipVerify = true;

          # router
          http.routers =
            (lib.mapAttrs' (
              service: value:
              lib.nameValuePair service {
                inherit service;
                entryPoints = [ "https" ];
                tls.certResolver = "myresolver";
                rule =
                  "Host(`${service}.${host}.${domain}`)"
                  +
                    lib.optionalString (value.methods != [ ])
                      " && (${lib.concatMapStringsSep " || " (m: "Method(`${m}`)") value.methods})";
                middlewares = [
                  "secureHeaders@file"
                  "ratelimit@file"
                ]
                ++ lib.optionals value.enableAuthelia [
                  "stripAuthHeaders@file"
                  "authelia@file"
                ];
              }
            ) cfg)
            // {
              # Dashboard
              dashboard = {
                rule = "Host(`traefik.${host}.${domain}`)";
                middlewares = [
                  "secureHeaders@file"
                  "ratelimit@file"
                  "stripAuthHeaders@file"
                  "authelia@file"
                ];
                entryPoints = [ "https" ];
                service = "api@internal";
                tls.certResolver = "myresolver";
              };
            };

          # services
          http.services = lib.mapAttrs' (
            service: value:
            lib.nameValuePair service {
              loadBalancer = {
                servers = [
                  {
                    url = "${value.protocol}://${value.host}:${toString value.port}";
                  }
                ];
                serversTransport = lib.mkIf value.insecureSkipVerify "insecure@file";
              };
            }
          ) cfg;
        };
      };
    };
in
{
  flake.modules.nixos.traefik.imports = [ dynamicModule ];
}
