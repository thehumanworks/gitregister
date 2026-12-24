# The oldest Git that gitregister supports (ARCHITECTURE 7.1: 2.34), built from the
# project's release tarball, for tests only. It is never on PATH: the dev shell names its
# `git` in GITREGISTER_OLD_GIT, and a test that wants it is told through
# GITREGISTER_TEST_OLD_GIT. Built small: no Perl, Python, Tcl or translations; with curl,
# so that http(s) remotes can be tried with it too.
{
  lib,
  stdenv,
  fetchurl,
  zlib,
  curl,
  libiconv,
}:
stdenv.mkDerivation rec {
  pname = "git-old";
  version = "2.34.8";

  src = fetchurl {
    url = "https://www.kernel.org/pub/software/scm/git/git-${version}.tar.xz";
    hash = "sha256-YAggs7f8I1T5bZR+1bxnVawkVg1NqXLmLruwHl4kWDo=";
  };

  buildInputs = [
    zlib
    curl
  ]
  ++ lib.optionals stdenv.hostPlatform.isDarwin [ libiconv ];

  # The tarball carries a generated `configure`; the Makefile alone is enough.
  dontConfigure = true;
  enableParallelBuilding = true;

  makeFlags = [
    "prefix=${placeholder "out"}"
    "SHELL_PATH=${stdenv.shell}"
    "CURL_CONFIG=${lib.getDev curl}/bin/curl-config"
    "NO_GETTEXT=1"
    "NO_PERL=1"
    "NO_PYTHON=1"
    "NO_TCLTK=1"
    "NO_EXPAT=1"
    "NO_OPENSSL=1"
    "NO_INSTALL_HARDLINKS=1"
  ];

  # A compiler of today reads C of 2021 more strictly than the one it was written for.
  env.NIX_CFLAGS_COMPILE = "-std=gnu99 -Wno-error";

  doCheck = false;

  meta = {
    description = "Git ${version}, the oldest version gitregister supports, for tests";
    license = lib.licenses.gpl2Only;
    mainProgram = "git";
  };
}
