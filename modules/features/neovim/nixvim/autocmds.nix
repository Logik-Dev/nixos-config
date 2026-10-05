_:
let

  flake.modules.generic.nixvim.imports = [ autocmds ];

  autocmds = {
    autoCmd = [
      {
        event = [ "BufWritePre" ];
        pattern = [
          "*.ts"
          "*.tsx"
          "*.mts"
          "*.cts"
          "*.js"
          "*.jsx"
          "*.mjs"
          "*.cjs"
        ];
        callback = {
          __raw = ''function(args) require("config.imports").add_missing_imports(args.buf) end'';
        };
      }
      {
        event = [ "BufWritePre" ];
        pattern = [ "*.rs" ];
        callback = {
          __raw = ''function(args) require("config.imports").remove_unused_imports(args.buf) end'';
        };
      }
    ];
  };

in
{
  inherit flake;
}
