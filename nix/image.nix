{ pkgs, flower, toolchain }:

let
  inherit (pkgs) lib;
  rust = pkgs.makeRustPlatform {
    cargo = toolchain;
    rustc = toolchain;
  };
  source = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../app/Cargo.toml
      ../app/src
      ../bin/stage-web
      ../core/Cargo.toml
      ../core/src
      ../gateway/Cargo.toml
      ../gateway/src
      ../web/Cargo.toml
      ../web/Trunk.toml
      ../web/index.html
      ../web/locales
      ../web/assets
      ../web/pwa
      ../web/src
      ../web/style.css
    ];
  };
  nativeTarget = pkgs.stdenv.hostPlatform.rust.rustcTarget;
  wasmTarget = "wasm32-unknown-unknown";

  overpip = rust.buildRustPackage {
    pname = "overpip";
    version = "0.1.0";
    src = source;
    cargoLock = {
      lockFile = ../Cargo.lock;
      outputHashes."flower-sdk-0.0.20261105" = flower.narHash;
    };
    nativeBuildInputs = [ pkgs.pkg-config pkgs.trunk pkgs.wasm-bindgen-cli pkgs.binaryen ];
    buildInputs = [ pkgs.openssl ];
    env.OVERPIP_ORIGIN = "https://overpip.cc.me";
    doCheck = false;
    buildPhase = ''
      runHook preBuild
      cargo build --offline --locked --release --target ${nativeTarget} --package overpip-gateway
      cargo build --offline --locked --release --target ${wasmTarget} --package overpip-app
      (cd web; trunk build --release --offline)
      runHook postBuild
    '';
    installPhase = ''
      runHook preInstall
      install -Dm755 target/${nativeTarget}/release/overpip-gateway "$out/bin/overpip-gateway"
      install -Dm755 bin/stage-web "$out/bin/stage-overpip-web"
      install -Dm644 target/${wasmTarget}/release/overpip_app.wasm "$out/share/overpip/app.wasm"
      cp -r web/dist "$out/share/overpip/dist"
      runHook postInstall
    '';
  };

  cargoFlower = rust.buildRustPackage {
    pname = "cargo-flower";
    version = "0.0.20261105";
    src = flower.outPath;
    cargoLock.lockFile = "${flower.outPath}/Cargo.lock";
    cargoBuildFlags = [ "--package" "cargo-flower" ];
    nativeBuildInputs = [ pkgs.clang pkgs.cmake pkgs.pkg-config ];
    buildInputs = [ pkgs.openssl ];
    env.LIBCLANG_PATH = lib.makeLibraryPath [ pkgs.llvmPackages.libclang.lib ];
    preBuild = ''
      # Keep Flower's bundled native dependencies. AWS-LC prefixes its symbols
      # so it can coexist with OpenSSL in the same executable.
      unset AWS_LC_SYS_USE_SYSTEM ZSTD_SYS_USE_PKG_CONFIG
    '';
    doCheck = false;
  };

  image = pkgs.dockerTools.buildLayeredImage {
    name = "overpip.local/overpip";
    contents = [
      (pkgs.buildEnv {
        name = "overpip-image-root";
        paths = [ overpip cargoFlower pkgs.busybox pkgs.cacert ];
        pathsToLink = [ "/bin" "/etc/ssl" "/share/overpip" ];
      })
    ];
    extraCommands = "mkdir -m 1777 tmp";
    config = {
      Entrypoint = [ "/bin/overpip-gateway" ];
      User = "10001:10001";
      Env = [
        "PATH=/bin"
        "SSL_CERT_FILE=/etc/ssl/certs/ca-bundle.crt"
        "HOST=0.0.0.0"
        "PORT=4280"
        "OVERPIP_DIST=/share/overpip/dist"
        "FLOWER_ENDPOINT=http://127.0.0.1:8188"
        "FLOWER_DATABASE=overpip"
      ];
      ExposedPorts."4280/tcp" = { };
    };
  };
in
pkgs.runCommand "overpip-oci.tar" {
  nativeBuildInputs = [ pkgs.skopeo ];
  passthru = { inherit (image) imageName imageTag; };
} ''
  skopeo --tmpdir "$TMPDIR" --insecure-policy copy --format oci \
    docker-archive:${image} oci:layout:${image.imageTag}
  tar --sort=name --mtime=@1 --owner=0 --group=0 --numeric-owner -C layout -cf "$out" blobs index.json oci-layout
''
