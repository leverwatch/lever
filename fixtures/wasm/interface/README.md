Function names per contract, produced independently of Lever by the Stellar CLI 30.0.1:

    stellar contract info interface --wasm ../cache/<label>.wasm --output rust \
      | grep -oE '^\s*fn [a-z0-9_]+' | sed -E 's/^\s*fn //' | LC_ALL=C sort

The golden test compares lever-wasm's spec reader against these lists.
