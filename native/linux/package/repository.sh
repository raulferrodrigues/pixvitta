#!/bin/bash
# Makes the .deb packages in a folder an APT repository: writes the list of
# them and signs it. The folder can then be served as it is, or as the files
# of a GitHub release.
#
# usage: repository.sh <folder> <signing key>
#
# The key is one in gpg's keyring. Needs apt-utils and gpg.
set -euo pipefail
cd "$1"
key=$2

apt-ftparchive packages . > Packages
apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=Pixvitta \
    -o APT::FTPArchive::Release::Label=Pixvitta \
    release . > Release.new
gpg --batch --yes --local-user "$key" --clearsign --output InRelease Release.new
rm Release.new
