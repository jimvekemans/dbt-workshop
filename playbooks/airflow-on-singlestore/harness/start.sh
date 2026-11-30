#!/bin/sh
# A throwaway SingleStore for the experiments: its own network, no published port, nothing of the workshop stack.
# Never point these scripts at workshop-singlestore or at a personal SingleStore container.
IMAGE="${S2_IMAGE:-ghcr.io/singlestore-labs/singlestoredb-dev:0.2.92}"
docker network create ms_test_net >/dev/null 2>&1
docker rm -f ms_s2 >/dev/null 2>&1
docker run -d --name ms_s2 --network ms_test_net --memory 4g -e ROOT_PASSWORD=ThrowawayPwd1 "$IMAGE" >/dev/null || exit 1
n=0
until docker exec ms_s2 singlestore -uroot -pThrowawayPwd1 -e "select 1" >/dev/null 2>&1; do
  n=$((n + 1)); [ "$n" -ge 60 ] && { echo "ms_s2 did not come up"; exit 1; }; sleep 3
done
echo "ms_s2 is up (network ms_test_net). Remove it with ./stop.sh"
