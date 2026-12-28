# Match Recorder - build and package only.
#
# Targets:
#   make deps           Download + build pinned FFmpeg/x264 static libraries (Win32 x86).
#   make build          Compile build/MatchRecorderCore.dll (Win32 x86).
#   make package        Build and create dist/MatchRecorder-<version>.zip (+ .sha256).
#   make release-deps   Package third_party/dist + licenses for a GitHub release asset.
#   make release        Create all release assets in dist/ (add-on zip, deps zip, GPL sources).
#   make test-tools     Compile the standalone test harnesses into tests/*.exe.
#   make clean          Remove build/, dist/ and generated test artifacts.
#   make distclean      clean + remove third_party/dist, third_party/cache and third_party/src.
#
# Release zips are written to dist/. Extract the add-on zip into
# UNI2-IM/Addons/ to install (or let the mod manager do it).
#
# Optional variables:
#   TC=<dir>            llvm-mingw bin directory (default below).
#   NASM=<path>         NASM executable (default: nasm in PATH, else local fallback).
#   FFMPEG_DIST=<dir>   Install prefix for the static FFmpeg/x264 libraries.
#   DEPS_CACHE=<dir>    Downloaded source tarballs (checksum-verified).
#   DEPS_PREFIX=<dir>   Configure prefix embedded in the static libraries (neutral).
#   JOBS=<n>            Parallel build jobs for `make deps` (default: nproc).
#   BUILD_DIR=<dir>     Default build.
#   DIST_DIR=<dir>      Default dist.
#   VERSION=<x.y.z>     Override the version read from addon/addon.ini.

TC ?= $(HOME)/build-uni2-mr/toolchain/llvm-mingw-20261215-msvcrt-ubuntu-22.04-x86_64/bin
CXX := $(TC)/i686-w64-mingw32-clang++
CC_CROSS := $(TC)/i686-w64-mingw32-gcc
AR := $(TC)/i686-w64-mingw32-ar
RANLIB := $(TC)/i686-w64-mingw32-ranlib
OBJDUMP := $(TC)/i686-w64-mingw32-objdump
NASM ?= $(shell command -v nasm 2>/dev/null || echo "$(HOME)/build-uni2-mr/nasm/nasm")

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
DEPS_PATH := $(abspath $(TC)):$(patsubst %/,%,$(dir $(abspath $(NASM)))):$$PATH
JOBS ?= $(shell nproc 2>/dev/null || echo 2)

BUILD_DIR ?= build
DIST_DIR ?= dist
VERSION ?= $(shell sed -n 's/^[[:space:]]*Version[[:space:]]*=[[:space:]]*//p' addon/addon.ini | tr -d '\r' | head -n1)

SOURCES := json util i18n audio_capture recorder controller dllmain
OBJS := $(addprefix $(BUILD_DIR)/obj/,$(addsuffix .o,$(SOURCES)))
CXXFLAGS := -std=c++17 -O2 -Wall -Wno-unused-function -I native/include -I $(FFMPEG_DIST)/include
SYS_LIBS := -lbcrypt -lole32 -lshell32
FFMPEG_LIBS := -lavformat -lavcodec -lswresample -lswscale -lavutil -lx264
LDLIBS := -L$(FFMPEG_DIST)/lib $(FFMPEG_LIBS) $(SYS_LIBS)
DLL := $(BUILD_DIR)/MatchRecorderCore.dll
REQUIRED_LIBS := libavformat libavcodec libswresample libswscale libavutil libx264

.PHONY: all deps deps-build build package release-deps release test-tools clean distclean check-env check-deps

all: build

check-env:
	@if [ -z "$(VERSION)" ]; then echo "ERROR: could not read Version from addon/addon.ini" >&2; exit 1; fi
	@if [ ! -x "$(CXX)" ]; then echo "ERROR: compiler not found: $(CXX)" >&2; echo "Set TC=/path/to/llvm-mingw/bin" >&2; exit 1; fi
	@for lib in $(REQUIRED_LIBS); do \
	  if [ ! -f "$(FFMPEG_DIST)/lib/$$lib.a" ]; then \
	    echo "ERROR: static library not found: $(FFMPEG_DIST)/lib/$$lib.a" >&2; \
	    echo "Run 'make deps' to build FFmpeg $(FFMPEG_VERSION) + x264 from source," >&2; \
	    echo "or extract the release win32-deps zip at the repository root." >&2; \
	    exit 1; \
	  fi; \
	done

check-deps:
	@if [ -z "$(VERSION)" ]; then echo "ERROR: could not read Version from addon/addon.ini" >&2; exit 1; fi
	@for tool in "$(CXX)" "$(CC_CROSS)" "$(AR)" "$(RANLIB)"; do \
	  if [ ! -x "$$tool" ]; then \
	    echo "ERROR: toolchain tool not found: $$tool" >&2; \
	    echo "Set TC=/path/to/llvm-mingw/bin" >&2; \
	    exit 1; \
	  fi; \
	done
	@if ! command -v "$(NASM)" >/dev/null 2>&1 && [ ! -x "$(NASM)" ]; then \
	  echo "ERROR: NASM not found: $(NASM)" >&2; \
	  echo "Set NASM=/path/to/nasm" >&2; \
	  exit 1; \
	fi
	@for tool in curl tar xz sha256sum; do \
	  command -v $$tool >/dev/null 2>&1 || { echo "ERROR: required tool not found: $$tool" >&2; exit 1; }; \
	done

deps: check-deps
	@if [ -f "$(DEPS_STAMP)" ] && [ -f "$(FFMPEG_DIST)/lib/libavcodec.a" ] && [ -f "$(FFMPEG_DIST)/include/x264.h" ]; then \
	  echo "[ok] third-party libraries already in $(FFMPEG_DIST)"; \
	else \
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
	@rm -rf "$(DEPS_SRC)"
	@printf '%s\n' "FFmpeg $(FFMPEG_VERSION)" "x264 $(X264_COMMIT)" > "$(DEPS_STAMP)"
	@echo "[ok] third-party libraries ready in $(FFMPEG_DIST)"

build: check-env $(DLL)

$(BUILD_DIR)/obj/%.o: native/src/%.cpp native/include/AddonApi.h
	@mkdir -p $(dir $@)
	@echo "[cc] $<"
	@$(CXX) $(CXXFLAGS) -c $< -o $@

$(DLL): $(OBJS)
	@mkdir -p $(dir $@)
	@echo "[ld] $@"
	@$(CXX) -shared -static -o $@ $(OBJS) -Wl,--kill-at $(LDLIBS)
	@echo "[ok] $@"
	@if [ -x "$(OBJDUMP)" ]; then $(OBJDUMP) -p $@ | sed -n '/Export Table/,/Import Table/p' | head -12; fi

# Builds the release zip only. Nothing is copied into the game or UNI2-IM folder.
package: check-env build
	@rm -rf "$(BUILD_DIR)/pkg"
	@mkdir -p "$(BUILD_DIR)/pkg/MatchRecorder/ui" "$(DIST_DIR)"
	@install -m 0644 addon/addon.ini "$(BUILD_DIR)/pkg/MatchRecorder/addon.ini"
	@install -m 0644 addon/main.lua "$(BUILD_DIR)/pkg/MatchRecorder/main.lua"
	@install -m 0644 addon/ui/logo.png "$(BUILD_DIR)/pkg/MatchRecorder/ui/logo.png"
	@install -m 0644 "$(DLL)" "$(BUILD_DIR)/pkg/MatchRecorder/MatchRecorderCore.dll"
	@rm -f "$(DIST_DIR)/MatchRecorder-$(VERSION).zip" "$(DIST_DIR)/MatchRecorder-$(VERSION).zip.sha256"
	@python3 -c 'import hashlib, pathlib, shutil, sys; name=sys.argv[1]; root=sys.argv[2]; base=sys.argv[3]; z=shutil.make_archive(name, "zip", root_dir=root, base_dir=base); p=pathlib.Path(z); h=hashlib.sha256(p.read_bytes()).hexdigest(); pathlib.Path(str(p)+".sha256").write_text(h+"  "+p.name+"\n"); print("Package:", z); print(h+"  "+p.name)' \
		"$(DIST_DIR)/MatchRecorder-$(VERSION)" "$(BUILD_DIR)/pkg" "MatchRecorder"
	@unzip -l "$(DIST_DIR)/MatchRecorder-$(VERSION).zip"

# Prebuilt static libraries + licenses for the GitHub release (and for offline rebuilds).
# Extract the zip at the repository root to populate third_party/dist.
release-deps: deps
	@rm -rf "$(BUILD_DIR)/pkg-deps"
	@mkdir -p "$(BUILD_DIR)/pkg-deps/third_party/dist/lib" "$(DIST_DIR)"
	@cp -R "$(FFMPEG_DIST)/include" "$(BUILD_DIR)/pkg-deps/third_party/dist/include"
	@cp "$(FFMPEG_DIST)/lib/"*.a "$(BUILD_DIR)/pkg-deps/third_party/dist/lib/"
	@cp -R third_party/licenses "$(BUILD_DIR)/pkg-deps/third_party/licenses"
	@install -m 0644 third_party/README.md third_party/SOURCES.md "$(BUILD_DIR)/pkg-deps/third_party/"
	@rm -f "$(DIST_DIR)/MatchRecorder-$(VERSION)-win32-deps.zip" "$(DIST_DIR)/MatchRecorder-$(VERSION)-win32-deps.zip.sha256"
	@python3 -c 'import hashlib, pathlib, shutil, sys; name=sys.argv[1]; root=sys.argv[2]; base=sys.argv[3]; z=shutil.make_archive(name, "zip", root_dir=root, base_dir=base); p=pathlib.Path(z); h=hashlib.sha256(p.read_bytes()).hexdigest(); pathlib.Path(str(p)+".sha256").write_text(h+"  "+p.name+"\n"); print("Package:", z); print(h+"  "+p.name)' \
		"$(DIST_DIR)/MatchRecorder-$(VERSION)-win32-deps" "$(BUILD_DIR)/pkg-deps" "third_party"
	@unzip -l "$(DIST_DIR)/MatchRecorder-$(VERSION)-win32-deps.zip"

# Complete GitHub release asset set: add-on zip, win32-deps zip and the two GPL source tarballs.
release: package release-deps
	@cp "$(FFMPEG_TARBALL)" "$(X264_TARBALL)" "$(DIST_DIR)/"
	@echo "[ok] release assets in $(DIST_DIR)/:"
	@ls -1 "$(DIST_DIR)"

# Optional developer harnesses (not part of the release).
test-tools: check-env
	@echo "[cc] tests/dll_harness.exe"
	@$(CXX) -std=c++17 -O2 -static -o tests/dll_harness.exe tests/dll_harness.cpp -I native/include
	@echo "[cc] tests/capture_harness.exe"
	@$(CXX) -std=c++17 -O2 -static -o tests/capture_harness.exe tests/capture_harness.cpp -I native/include -ldsound -lole32 -luuid -luser32
	@echo "[cc] tests/audio_probe.exe"
	@$(CXX) -std=c++17 -O2 -static -o tests/audio_probe.exe tests/audio_probe.cpp -ldsound -lole32 -loleaut32 -luuid -luser32 -ladvapi32
	@echo "[cc] tests/encode_test.exe"
	@$(CXX) -std=c++17 -O2 -static -o tests/encode_test.exe tests/encode_test.cpp -I $(FFMPEG_DIST)/include $(LDLIBS)
	@echo "[ok] test tools built in tests/"

clean:
	@rm -rf "$(BUILD_DIR)" "$(DIST_DIR)" tests/*.exe tests/harness_work tests/capture_work
	@echo "Cleaned build/, dist/ and test artifacts."

distclean: clean
	@rm -rf "$(FFMPEG_DIST)" "$(DEPS_CACHE)" "$(DEPS_SRC)"
	@echo "Removed downloaded/built third-party dependencies."
