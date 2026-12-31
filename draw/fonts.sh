set -euo pipefail
mkdir -p observations
if [[ $1 = desktop ]]; then
  sudo apt-get install -y --no-install-recommends fonts-noto-cjk fonts-noto-color-emoji fonts-dejavu-core fonts-liberation fonts-noto-core fonts-ubuntu
fi
fc-list --format '%{family}\t%{style}\t%{file}\n' | LC_ALL=C sort > "observations/fonts-$1.tsv"
for point in 4e2d 3042 1d11e 2669 1f642; do
  printf '%s: ' "$point"
  fc-list ":charset=$point" family | sort -u | paste -sd, -
done | tee "observations/coverage-$1.txt"
fc-list --format '%{charset}\n' | sort -u > "observations/charset-$1.txt"
