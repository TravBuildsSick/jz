#!/bin/bash
# c
for f in "$@"; do echo "${f%.txt}" 'raw' $((1 + 2)) | grep -v x > /dev/null; done
