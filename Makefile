IMAGE_NAME ?= upnplay
IMAGE_TAG  ?= 0.1.0

.PHONY: build test docker docs-build docs-serve web-build

web-build:
	@if [ ! -d web/node_modules ]; then npm --prefix web install; fi
	npm --prefix web run build

build: web-build
	cargo build --release

test: web-build
	npm --prefix web run check
	cargo test

docker:
	docker build -t $(IMAGE_NAME):$(IMAGE_TAG) -t $(IMAGE_NAME):latest .

docs-build:
	zola --root docs check
	zola --root docs build

docs-serve:
	zola --root docs serve
