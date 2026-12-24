package main

import (
	"log"

	"github.com/lariv-in/lariv/core"
	commands "github.com/lariv-in/lariv/plugins/commands/lib"
	config "github.com/lariv-in/lariv/plugins/config/lib"
	http_server "github.com/lariv-in/lariv/plugins/http_server/lib"
	migration "github.com/lariv-in/lariv/plugins/migration/lib"
	pgdb "github.com/lariv-in/lariv/plugins/pgdb/lib"

	"lariv-benchmark/benchmark"
)

func main() {
	err := core.Run(
		config.GetPlugin(),
		commands.GetPlugin(),
		pgdb.GetPlugin(),
		migration.GetPlugin(),
		http_server.GetPlugin(),
		benchmark.GetPlugin(),
	)
	if err != nil {
		log.Fatal(err)
	}
}
