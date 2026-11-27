# Lighthouse dev environment.
#
# Quick start:
#   make dev            Start the API server and frontend together.
#
# Override ports/endpoint/config on the command line, e.g.:
#   make dev API_PORT=5000
#   make dev-frontend API_ENDPOINT=https://staging.example.com
#   make create-account EMAIL=you@example.com

# --- Config -----------------------------------------------------------------
API_PORT     ?= 4459
API_ENDPOINT ?= http://localhost:$(API_PORT)
FRONTEND_DIR ?= frontend
CONFIG       ?= ../example/lighthouse-dev-config.toml

.DEFAULT_GOAL := help
.PHONY: help dev dev-server dev-frontend create-account reset-password

help: ## Show this help
	@echo "Lighthouse make targets:"
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) \
		| awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-16s\033[0m %s\n", $$1, $$2}'
	@echo ""
	@echo "Config (override with VAR=value): API_PORT=$(API_PORT) API_ENDPOINT=$(API_ENDPOINT) CONFIG=$(CONFIG)"

dev: ## Run the API server and frontend together (Ctrl-C stops both)
	@chmod +x ./make/scripts/dev.sh
	@API_PORT="$(API_PORT)" API_ENDPOINT="$(API_ENDPOINT)" FRONTEND_DIR="$(FRONTEND_DIR)" CONFIG="$(CONFIG)" \
		./make/scripts/dev.sh

dev-server: ## Run only the Rust API server (on API_PORT)
	cd server && LIGHTHOUSE_ADDRESS=0.0.0.0:$(API_PORT) cargo run -- --config $(CONFIG)

dev-frontend: ## Run only the Next.js frontend (pointed at API_ENDPOINT)
	cd $(FRONTEND_DIR) && NEXT_PUBLIC_api_endpoint="$(API_ENDPOINT)" npm run dev

create-account: ## Create an account: make create-account EMAIL=you@example.com
	cd server && cargo run -- --config $(CONFIG) create-account $(EMAIL)

reset-password: ## Set a new password: make reset-password EMAIL=you@example.com
	cd server && cargo run -- --config $(CONFIG) reset-password $(EMAIL)
