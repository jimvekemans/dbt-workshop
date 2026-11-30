#!/bin/sh
docker rm -f ms_s2 >/dev/null 2>&1
docker network rm ms_test_net >/dev/null 2>&1
echo "ms_s2 and ms_test_net removed"
