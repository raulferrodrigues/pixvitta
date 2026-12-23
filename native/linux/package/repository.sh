#!/bin/bash
# Makes the .deb packages in a folder an APT repository: writes the list of
# them and signs it. The folder then has the files of a GitHub release.
#
# usage: repository.sh <folder> <signing key> <tag>
#
# The key is one in gpg's keyring, and the tag is the release's: "nightly-apt",
# or a stable version's, such as v1.9.0. Needs apt-utils and gpg.
set -euo pipefail
cd "$1"
key=$2
tag=$3
# What the package's list of sources calls it.
suite=latest/download/
[ "$tag" = nightly-apt ] && suite=download/nightly-apt/

# Each package is listed at its own release, so that a system with a list from
# before the newest one can still download what it names.
apt-ftparchive packages . | sed "s|^Filename: \./|Filename: download/$tag/|" > Packages
apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=Pixvitta \
    -o APT::FTPArchive::Release::Label=Pixvitta \
    -o APT::FTPArchive::Release::Suite="$suite" \
    release . > Release.new
gpg --batch --yes --local-user "$key" --clearsign --output InRelease Release.new
rm Release.new
