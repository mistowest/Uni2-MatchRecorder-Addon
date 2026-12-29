# Match Recorder - build and package only.
#
# Targets:
#   make deps           Download + build pinned FFmpeg/x264 static libraries (Win32 x86).
#   make build          Compile build/MatchRecorderCore.dll from the Rust workspace (Win32 x86).
#   make package        Build and create dist/MatchRecorder-<version>.zip (+ .sha256).
#   make release-deps   Package third_party/dist + licenses for a GitHub release asset.
#   make release        Create all release assets in dist/ (add-on zip, deps zip, GPL sources).
#   make clean          Remove build/, dist/ and Cargo build artifacts.
#   make distclean      clean + remove third_party/dist, third_party/cache and third_party/src.
#
# Release zips are written to dist/. Extract the add-on zip into
# UNI2-IM/Addons/ to install (or let the mod manager do it).
#
# Optional variables:
#   TC=<dir>            GNU MinGW-w64 i686 bin directory (default: auto-detected from PATH, else /usr/bin).
#   NASM=<path>         NASM executable (default: nasm in PATH).
#   FFMPEG_DIST=<dir>   Install prefix for the static FFmpeg/x264 libraries.
#   DEPS_CACHE=<dir>    Downloaded source tarballs (checksum-verified).
#   DEPS_PREFIX=<dir>   Configure prefix embedded in the static libraries (neutral).
#   JOBS=<n>            Parallel build jobs for `make deps` (default: nproc).
#   CARGO=<path>        Cargo executable (default: cargo).
#   RUST_TARGET=<triple> Rust target triple (default: i686-pc-windows-gnu).
#   CARGO_TARGET_DIR=<dir> Cargo target directory (default: target).
#   RUST_LINKER=<path>  Linker for the Rust Windows GNU target (default: $(TC)/i686-w64-mingw32-gcc;
#                       must match the toolchain that built third_party/dist).
#   BUILD_DIR=<dir>     Default build.
#   DIST_DIR=<dir>      Default dist.
#   VERSION=<x.y.z>     Override the version read from addon/addon.ini.

# One GNU MinGW-w64 i686 toolchain builds FFmpeg/x264 and links the Rust DLL.
# Mixing toolchains (for example llvm-mingw-built static libraries with the GNU
# linker, or vice versa) breaks libgcc/ftime symbols at link time.
TC ?= $(shell dirname "$$(command -v i686-w64-mingw32-gcc 2>/dev/null || echo /usr/bin/i686-w64-mingw32-gcc)")
CC_CROSS := $(abspath $(TC)/i686-w64-mingw32-gcc)
AR := $(abspath $(TC)/i686-w64-mingw32-ar)
RANLIB := $(abspath $(TC)/i686-w64-mingw32-ranlib)
CC_VERSION := $(shell "$(CC_CROSS)" --version 2>/dev/null | head -n 1)
NASM ?= nasm

FFMPEG_DIST ?= third_party/dist
FFMPEG_VERSION := 7.1.1
FFMPEG_URL := https://ffmpeg.org/releases/ffmpeg-$(FFMPEG_VERSION).tar.xz
FFMPEG_SHA256 := 733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1
X264_COMMIT := c24e06c2e184345ceb33eb20a15d1024d9fd3497
X264_URL := https://github.com/mirror/x264/archive/$(X264_COMMIT).tar.gz
X264_SHA256 := 090d730e867fc63631782a1287974635d1237d0fa7c6fd1d09fd543620a56689
DEPS_CACHE ?= third_party/cache
DEPS_SRC ?= third_party/src
DEPS_PREFIX ?= /opt/uni2-mr
FFMPEG_TARBALL := $(DEPS_CACHE)/ffmpeg-$(FFMPEG_VERSION).tar.xz
X264_TARBALL := $(DEPS_CACHE)/x264-$(X264_COMMIT).tar.gz
FFMPEG_SRC := $(DEPS_SRC)/ffmpeg
X264_SRC := $(DEPS_SRC)/x264
DEPS_LOGS := $(abspath $(DEPS_SRC))/logs
DEPS_STAGE := $(abspath $(DEPS_SRC))/stage
DEPS_STAGE_PREFIX := $(DEPS_STAGE)$(DEPS_PREFIX)
DEPS_STAMP := $(FFMPEG_DIST)/.matchrecorder-deps
DEPS_FORMAT := 1
# Bump when the FFmpeg/x264 build configuration changes. Keep in sync with native/build.rs.
DEPS_CONFIG_ID := minimal-static-gpl-v1
DEPS_PATH := $(abspath $(TC)):$(patsubst %/,%,$(dir $(abspath $(NASM)))):$$PATH
JOBS ?= $(shell nproc 2>/dev/null || echo 2)

CARGO ?= cargo
PYTHON ?= python3
RUST_TARGET ?= i686-pc-windows-gnu
CARGO_TARGET_DIR ?= target
RUST_LINKER ?= $(CC_CROSS)

BUILD_DIR ?= build
DIST_DIR ?= dist
VERSION ?= $(shell sed -n 's/^[[:space:]]*Version[[:space:]]*=[[:space:]]*//p' addon/addon.ini | tr -d '\r' | head -n1)

RUST_DLL := $(CARGO_TARGET_DIR)/$(RUST_TARGET)/release/match_recorder_native.dll
RUST_LINKER_ENV := CARGO_TARGET_$(shell echo "$(RUST_TARGET)" | tr '[:lower:]-' '[:upper:]_')_LINKER
DLL := $(BUILD_DIR)/MatchRecorderCore.dll
REQUIRED_LIBS := libavformat libavcodec libswresample libswscale libavutil libx264

.PHONY: all deps deps-build build rust-build verify-dll package release-deps release clean distclean check-env check-deps check-rust

all: build

check-env:
	@if [ -z "$(VERSION)" ]; then echo "ERROR: could not read Version from addon/addon.ini" >&2; exit 1; fi
	@if ! grep -Fq "pub const NATIVE_VERSION: &str = \"$(VERSION)\";" src/platform.rs; then \
	  echo "ERROR: NATIVE_VERSION in src/platform.rs does not match Version $(VERSION)" >&2; \
	  exit 1; \
	fi
	@for lib in $(REQUIRED_LIBS); do \
	  if [ ! -f "$(FFMPEG_DIST)/lib/$$lib.a" ]; then \
	    echo "ERROR: static library not found: $(FFMPEG_DIST)/lib/$$lib.a" >&2; \
	    echo "Run 'make deps' to build FFmpeg $(FFMPEG_VERSION) + x264 from source" >&2; \
	    echo "with $(CC_CROSS)." >&2; \
	    exit 1; \
	  fi; \
	done
	@if [ ! -f "$(DEPS_STAMP)" ]; then \
	  echo "ERROR: dependency manifest not found: $(DEPS_STAMP)" >&2; \
	  echo "Run 'make deps' to rebuild FFmpeg $(FFMPEG_VERSION) + x264 with $(CC_VERSION)." >&2; \
	  exit 1; \
	fi
	@for entry in "format=$(DEPS_FORMAT)" "ffmpeg=$(FFMPEG_VERSION)" "x264=$(X264_COMMIT)" "config=$(DEPS_CONFIG_ID)" "cc=$(CC_VERSION)"; do \
	  if ! grep -qxF "$$entry" "$(DEPS_STAMP)"; then \
	    echo "ERROR: $(DEPS_STAMP) does not match this build (missing '$$entry')." >&2; \
	    echo "It was built with a different toolchain or configuration; run 'make deps' to rebuild it." >&2; \
	    exit 1; \
	  fi; \
	done
	@if [ "$(abspath $(RUST_LINKER))" != "$(CC_CROSS)" ]; then \
	  echo "ERROR: RUST_LINKER=$(RUST_LINKER) differs from the dependency toolchain linker $(CC_CROSS)." >&2; \
	  echo "Unset RUST_LINKER (the Makefile selects the matching linker) or rebuild deps with the same TC." >&2; \
	  exit 1; \
	fi

check-deps:
	@if [ -z "$(VERSION)" ]; then echo "ERROR: could not read Version from addon/addon.ini" >&2; exit 1; fi
	@for tool in "$(CC_CROSS)" "$(AR)" "$(RANLIB)"; do \
	  if [ ! -x "$$tool" ]; then \
	    echo "ERROR: GNU MinGW-w64 i686 tool not found: $$tool" >&2; \
	    echo "Install gcc-mingw-w64-i686 and binutils-mingw-w64-i686 (Debian/Ubuntu)," >&2; \
	    echo "or set TC=/path/to/gnu-mingw/bin." >&2; \
	    exit 1; \
	  fi; \
	done
	@if "$(CC_CROSS)" --version 2>/dev/null | head -n 1 | grep -qiE 'clang|llvm'; then \
	  echo "ERROR: $(CC_CROSS) is LLVM/Clang MinGW, not GNU MinGW-w64." >&2; \
	  echo "This project builds the pinned FFmpeg/x264 libraries and links the Rust DLL with" >&2; \
	  echo "one GNU MinGW-w64 i686 toolchain; mixing LLVM-MinGW breaks libgcc/ftime symbols." >&2; \
	  echo "Install gcc-mingw-w64-i686 binutils-mingw-w64-i686 and use the default TC (or TC=/usr/bin)." >&2; \
	  exit 1; \
	fi
	@libgcc="$$("$(CC_CROSS)" -print-libgcc-file-name 2>/dev/null)"; \
	 if [ ! -f "$$libgcc" ] || [ ! -f "$$(dirname "$$libgcc")/libgcc_eh.a" ]; then \
	   echo "ERROR: GNU MinGW-w64 i686 runtime libraries (libgcc.a/libgcc_eh.a) not found for $(CC_CROSS)." >&2; \
	   echo "Install gcc-mingw-w64-i686 (and binutils-mingw-w64-i686)." >&2; \
	   exit 1; \
	 fi
	@ld="$$("$(CC_CROSS)" -print-prog-name=ld 2>/dev/null)"; \
	 if [ -x "$$ld" ]; then \
	   v="$$("$$ld" --version 2>/dev/null | sed -n '1s/.* \([0-9][0-9.]*\).*/\1/p')"; \
	   if [ -n "$$v" ] && [ "$$(printf '%s\n' '2.44' "$$v" | sort -V | head -n1)" != "2.44" ]; then \
	     echo "ERROR: GNU ld $$v emits corrupt PE base relocations for TLS; install binutils >= 2.44 or set TC to a fixed toolchain." >&2; \
	     exit 1; \
	   fi; \
	 fi
	@if ! command -v "$(NASM)" >/dev/null 2>&1 && [ ! -x "$(NASM)" ]; then \
	  echo "ERROR: NASM not found: $(NASM)" >&2; \
	  echo "Install nasm or set NASM=/path/to/nasm." >&2; \
	  exit 1; \
	fi
	@for tool in curl tar xz sha256sum; do \
	  command -v $$tool >/dev/null 2>&1 || { echo "ERROR: required tool not found: $$tool" >&2; exit 1; }; \
	done

deps: check-deps
	@ok=1; \
	for lib in $(REQUIRED_LIBS); do \
	  [ -f "$(FFMPEG_DIST)/lib/$$lib.a" ] || ok=0; \
	done; \
	if [ "$$ok" = 1 ] && [ -f "$(DEPS_STAMP)" ] && [ -f "$(FFMPEG_DIST)/include/x264.h" ] && \
	   [ -f "$(FFMPEG_DIST)/include/libavutil/ffversion.h" ] && \
	   grep -qxF "format=$(DEPS_FORMAT)" "$(DEPS_STAMP)" && \
	   grep -qxF "ffmpeg=$(FFMPEG_VERSION)" "$(DEPS_STAMP)" && \
	   grep -qxF "x264=$(X264_COMMIT)" "$(DEPS_STAMP)" && \
	   grep -qxF "config=$(DEPS_CONFIG_ID)" "$(DEPS_STAMP)" && \
	   grep -qxF "cc=$(CC_VERSION)" "$(DEPS_STAMP)"; then \
	  echo "[ok] third-party libraries in $(FFMPEG_DIST) match $(CC_VERSION)"; \
	else \
	  echo "[deps] rebuilding FFmpeg $(FFMPEG_VERSION) + x264 with $(CC_VERSION)"; \
	  $(MAKE) --no-print-directory deps-build; \
	fi

# Download the pinned upstream source tarballs (SHA-256 verified) and build only the static
# libraries the DLL needs (no avdevice/avfilter/postproc, no network, no examples/pkg-config/docs),
# with a neutral configure prefix and GPL compliance flags.
deps-build: check-deps
	@mkdir -p "$(DEPS_CACHE)"
	@if [ -f "$(FFMPEG_TARBALL)" ] && echo "$(FFMPEG_SHA256)  $(FFMPEG_TARBALL)" | sha256sum -c - >/dev/null 2>&1; then \
	  echo "[dl] cached $(notdir $(FFMPEG_TARBALL))"; \
	else \
	  echo "[dl] $(FFMPEG_URL)"; \
	  rm -f "$(FFMPEG_TARBALL).part"; \
	  if curl -fL --retry 3 --connect-timeout 20 -o "$(FFMPEG_TARBALL).part" "$(FFMPEG_URL)" && \
	     echo "$(FFMPEG_SHA256)  $(FFMPEG_TARBALL).part" | sha256sum -c - >/dev/null; then \
	    mv "$(FFMPEG_TARBALL).part" "$(FFMPEG_TARBALL)"; \
	  else \
	    rm -f "$(FFMPEG_TARBALL).part"; exit 1; \
	  fi; \
	fi
	@if [ -f "$(X264_TARBALL)" ] && echo "$(X264_SHA256)  $(X264_TARBALL)" | sha256sum -c - >/dev/null 2>&1; then \
	  echo "[dl] cached $(notdir $(X264_TARBALL))"; \
	else \
	  echo "[dl] $(X264_URL)"; \
	  rm -f "$(X264_TARBALL).part"; \
	  if curl -fL --retry 3 --connect-timeout 20 -o "$(X264_TARBALL).part" "$(X264_URL)" && \
	     echo "$(X264_SHA256)  $(X264_TARBALL).part" | sha256sum -c - >/dev/null; then \
	    mv "$(X264_TARBALL).part" "$(X264_TARBALL)"; \
	  else \
	    rm -f "$(X264_TARBALL).part"; exit 1; \
	  fi; \
	fi
	@echo "[deps] x264 $(X264_COMMIT) + FFmpeg $(FFMPEG_VERSION) -> $(FFMPEG_DIST)"
	@rm -rf "$(DEPS_SRC)" "$(FFMPEG_DIST)"
	@mkdir -p "$(X264_SRC)" "$(FFMPEG_SRC)" "$(FFMPEG_DIST)" "$(DEPS_LOGS)"
	@tar -xzf "$(X264_TARBALL)" --strip-components=1 -C "$(X264_SRC)"
	@tar -xJf "$(FFMPEG_TARBALL)" --strip-components=1 -C "$(FFMPEG_SRC)"
	@echo "[deps] configuring/building x264 (static, i686-w64-mingw32)"
	@cd "$(X264_SRC)" && PATH="$(DEPS_PATH)" ./configure --prefix="$(DEPS_PREFIX)" \
	  --host=i686-w64-mingw32 --cross-prefix=i686-w64-mingw32- \
	  --enable-static --disable-cli --disable-opencl --disable-lavf --disable-ffms --disable-gpac \
	  --disable-swscale --disable-avs --disable-interlaced > "$(DEPS_LOGS)/x264-configure.log" 2>&1 \
	  || { tail -n 60 "$(DEPS_LOGS)/x264-configure.log"; exit 1; }
	@cd "$(X264_SRC)" && PATH="$(DEPS_PATH)" $(MAKE) -j$(JOBS) > "$(DEPS_LOGS)/x264-make.log" 2>&1 \
	  || { tail -n 60 "$(DEPS_LOGS)/x264-make.log"; exit 1; }
	@cd "$(X264_SRC)" && PATH="$(DEPS_PATH)" $(MAKE) install DESTDIR="$(DEPS_STAGE)" > "$(DEPS_LOGS)/x264-install.log" 2>&1 \
	  || { tail -n 60 "$(DEPS_LOGS)/x264-install.log"; exit 1; }
	@echo "[deps] configuring/building FFmpeg (minimal static, GPL)"
	@cd "$(FFMPEG_SRC)" && PATH="$(DEPS_PATH)" \
	  PKG_CONFIG_LIBDIR="$(DEPS_STAGE_PREFIX)/lib/pkgconfig" \
	  PKG_CONFIG_PATH="$(DEPS_STAGE_PREFIX)/lib/pkgconfig" \
	  ./configure --prefix="$(DEPS_PREFIX)" \
	  --target-os=mingw32 --arch=x86 --cpu=i686 --cross-prefix=i686-w64-mingw32- \
	  --pkg-config=pkg-config --pkg-config-flags="--static --define-prefix" \
	  --enable-static --disable-shared --disable-programs --disable-doc --disable-debug \
	  --disable-everything --disable-autodetect --disable-network \
	  --disable-avdevice --disable-avfilter --disable-postproc \
	  --enable-avcodec --enable-avformat --enable-avutil --enable-swscale --enable-swresample \
	  --enable-gpl --enable-libx264 \
	  --enable-encoder=libx264 --enable-encoder=aac \
	  --enable-muxer=mp4 --enable-muxer=matroska \
	  --enable-demuxer=matroska --enable-demuxer=mov \
	  --enable-decoder=h264 --enable-parser=h264 --enable-protocol=file \
	  --extra-cflags="-O2" > "$(DEPS_LOGS)/ffmpeg-configure.log" 2>&1 \
	  || { tail -n 80 "$(DEPS_LOGS)/ffmpeg-configure.log"; exit 1; }
	@for flag in CONFIG_NETWORK CONFIG_AVDEVICE CONFIG_AVFILTER CONFIG_POSTPROC; do \
	  if grep -Eq "^#define $$flag 1$$" "$(FFMPEG_SRC)/config.h"; then \
	    echo "ERROR: FFmpeg configure unexpectedly enabled $$flag" >&2; \
	    exit 1; \
	  fi; \
	done
	@cd "$(FFMPEG_SRC)" && PATH="$(DEPS_PATH)" $(MAKE) -j$(JOBS) > "$(DEPS_LOGS)/ffmpeg-make.log" 2>&1 \
	  || { tail -n 80 "$(DEPS_LOGS)/ffmpeg-make.log"; exit 1; }
	@# FFmpeg 7.1.1 builds h2645_sei.o (H.264 SEI) but only packs aom_film_grain.o when HEVC_SEI is
	@# enabled. Add the already-built object to the archive (no source changes).
	@cd "$(FFMPEG_SRC)" && PATH="$(DEPS_PATH)" $(MAKE) libavcodec/aom_film_grain.o >> "$(DEPS_LOGS)/ffmpeg-make.log" 2>&1 \
	  || { tail -n 80 "$(DEPS_LOGS)/ffmpeg-make.log"; exit 1; }
	@"$(AR)" r "$(FFMPEG_SRC)/libavcodec/libavcodec.a" "$(FFMPEG_SRC)/libavcodec/aom_film_grain.o" >/dev/null
	@"$(RANLIB)" "$(FFMPEG_SRC)/libavcodec/libavcodec.a"
	@cd "$(FFMPEG_SRC)" && PATH="$(DEPS_PATH)" $(MAKE) install DESTDIR="$(DEPS_STAGE)" > "$(DEPS_LOGS)/ffmpeg-install.log" 2>&1 \
	  || { tail -n 80 "$(DEPS_LOGS)/ffmpeg-install.log"; exit 1; }
	@mkdir -p "$(FFMPEG_DIST)/include" "$(FFMPEG_DIST)/lib"
	@cp -R "$(DEPS_STAGE_PREFIX)/include/." "$(FFMPEG_DIST)/include/"
	@cp "$(DEPS_STAGE_PREFIX)/lib/"*.a "$(FFMPEG_DIST)/lib/"
	@for lib in $(REQUIRED_LIBS); do \
	  test -f "$(FFMPEG_DIST)/lib/$$lib.a" || { echo "ERROR: missing $(FFMPEG_DIST)/lib/$$lib.a after build" >&2; exit 1; }; \
	done
	@test -f "$(FFMPEG_DIST)/include/x264.h" || { echo "ERROR: missing $(FFMPEG_DIST)/include/x264.h after build" >&2; exit 1; }
	@grep -Fq '#define FFMPEG_VERSION "$(FFMPEG_VERSION)"' "$(FFMPEG_DIST)/include/libavutil/ffversion.h" \
	  || { echo "ERROR: installed FFmpeg headers do not report version $(FFMPEG_VERSION)" >&2; exit 1; }
	@rm -rf "$(DEPS_SRC)"
	@printf '%s\n' \
	  "format=$(DEPS_FORMAT)" \
	  "ffmpeg=$(FFMPEG_VERSION)" \
	  "x264=$(X264_COMMIT)" \
	  "config=$(DEPS_CONFIG_ID)" \
	  "cc=$(CC_VERSION)" > "$(DEPS_STAMP)"
	@echo "[ok] third-party libraries ready in $(FFMPEG_DIST) (built with $(CC_VERSION))"

check-rust:
	@if ! command -v "$(CARGO)" >/dev/null 2>&1; then \
	  echo "ERROR: cargo not found; install Rust stable and the $(RUST_TARGET) target" >&2; \
	  exit 1; \
	fi
	@if command -v rustup >/dev/null 2>&1 && ! rustup target list --installed 2>/dev/null | grep -qx "$(RUST_TARGET)"; then \
	  echo "ERROR: Rust target $(RUST_TARGET) is not installed (run: rustup target add $(RUST_TARGET))" >&2; \
	  exit 1; \
	fi

rust-build: check-env check-rust
	@echo "[cargo] match-recorder-native ($(RUST_TARGET), release)"
	@FFMPEG_DIST="$(abspath $(FFMPEG_DIST))" \
	 $(RUST_LINKER_ENV)="$(RUST_LINKER)" \
	 $(CARGO) build --locked -p match-recorder-native --target $(RUST_TARGET) --release
	@mkdir -p "$(BUILD_DIR)"
	@install -m 0644 "$(RUST_DLL)" "$(DLL)"
	@"$(PYTHON)" scripts/verify-dll.py "$(DLL)"
	@echo "[ok] $@"

build: rust-build

verify-dll:
	@test -s "$(DLL)" || { echo "ERROR: DLL not found: $(DLL)" >&2; exit 1; }
	@"$(PYTHON)" scripts/verify-dll.py "$(DLL)"

# Builds the release zip only. Nothing is copied into the game or UNI2-IM folder.
package: check-env build
	@rm -rf "$(BUILD_DIR)/pkg"
	@mkdir -p "$(BUILD_DIR)/pkg/MatchRecorder/ui" "$(DIST_DIR)"
	@install -m 0644 addon/addon.ini "$(BUILD_DIR)/pkg/MatchRecorder/addon.ini"
	@install -m 0644 addon/main.lua "$(BUILD_DIR)/pkg/MatchRecorder/main.lua"
	@install -m 0644 addon/ui/logo.png "$(BUILD_DIR)/pkg/MatchRecorder/ui/logo.png"
	@install -m 0644 "$(DLL)" "$(BUILD_DIR)/pkg/MatchRecorder/MatchRecorderCore.dll"
	@rm -f "$(DIST_DIR)/MatchRecorder-$(VERSION).zip" "$(DIST_DIR)/MatchRecorder-$(VERSION).zip.sha256"
	@$(PYTHON) -c 'import hashlib, pathlib, shutil, sys; name=sys.argv[1]; root=sys.argv[2]; base=sys.argv[3]; z=shutil.make_archive(name, "zip", root_dir=root, base_dir=base); p=pathlib.Path(z); h=hashlib.sha256(p.read_bytes()).hexdigest(); pathlib.Path(str(p)+".sha256").write_text(h+"  "+p.name+"\n"); print("Package:", z); print(h+"  "+p.name)' \
		"$(DIST_DIR)/MatchRecorder-$(VERSION)" "$(BUILD_DIR)/pkg" "MatchRecorder"
	@unzip -l "$(DIST_DIR)/MatchRecorder-$(VERSION).zip"

# Prebuilt static libraries + licenses for the GitHub release (and for offline rebuilds).
# Extract the zip at the repository root to populate third_party/dist.
release-deps: deps
	@rm -rf "$(BUILD_DIR)/pkg-deps"
	@mkdir -p "$(BUILD_DIR)/pkg-deps/third_party/dist/lib" "$(DIST_DIR)"
	@cp -R "$(FFMPEG_DIST)/include" "$(BUILD_DIR)/pkg-deps/third_party/dist/include"
	@cp "$(FFMPEG_DIST)/lib/"*.a "$(BUILD_DIR)/pkg-deps/third_party/dist/lib/"
	@install -m 0644 "$(DEPS_STAMP)" "$(BUILD_DIR)/pkg-deps/third_party/dist/.matchrecorder-deps"
	@cp -R third_party/licenses "$(BUILD_DIR)/pkg-deps/third_party/licenses"
	@install -m 0644 third_party/README.md third_party/SOURCES.md "$(BUILD_DIR)/pkg-deps/third_party/"
	@rm -f "$(DIST_DIR)/MatchRecorder-$(VERSION)-win32-deps.zip" "$(DIST_DIR)/MatchRecorder-$(VERSION)-win32-deps.zip.sha256"
	@$(PYTHON) -c 'import hashlib, pathlib, shutil, sys; name=sys.argv[1]; root=sys.argv[2]; base=sys.argv[3]; z=shutil.make_archive(name, "zip", root_dir=root, base_dir=base); p=pathlib.Path(z); h=hashlib.sha256(p.read_bytes()).hexdigest(); pathlib.Path(str(p)+".sha256").write_text(h+"  "+p.name+"\n"); print("Package:", z); print(h+"  "+p.name)' \
		"$(DIST_DIR)/MatchRecorder-$(VERSION)-win32-deps" "$(BUILD_DIR)/pkg-deps" "third_party"
	@unzip -l "$(DIST_DIR)/MatchRecorder-$(VERSION)-win32-deps.zip"

# Complete GitHub release asset set: add-on zip, win32-deps zip and the two GPL source tarballs.
release: package release-deps
	@cp "$(FFMPEG_TARBALL)" "$(X264_TARBALL)" "$(DIST_DIR)/"
	@echo "[ok] release assets in $(DIST_DIR)/:"
	@ls -1 "$(DIST_DIR)"

clean:
	@rm -rf "$(BUILD_DIR)" "$(DIST_DIR)" "$(CARGO_TARGET_DIR)"
	@echo "Cleaned build/, dist/ and Cargo artifacts."

distclean: clean
	@rm -rf "$(FFMPEG_DIST)" "$(DEPS_CACHE)" "$(DEPS_SRC)"
	@echo "Removed downloaded/built third-party dependencies."
