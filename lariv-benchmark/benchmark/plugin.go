package benchmark

import (
	"net/http"

	"github.com/google/uuid"
	"github.com/lariv-in/lariv/core"
	httpserverlib "github.com/lariv-in/lariv/plugins/http_server/lib"
	migrationlib "github.com/lariv-in/lariv/plugins/migration/lib"
	pgdblib "github.com/lariv-in/lariv/plugins/pgdb/lib"
)

var RegisterPhaseMeta = core.PhaseMeta{
	Name:        "lariv.benchmark.register",
	Version:     "v0.0.1",
	Fingerprint: uuid.MustParse("b66a647a-6df4-44f7-a229-a5f94b89be2c"),
	Url:         "https://github.com/lariv-in/benchmarks/lariv-benchmark",
}

func GetPlugin() core.Plugin {
	return core.Plugin{
		Name:        "lariv.benchmark",
		Version:     "v0.0.1",
		Fingerprint: uuid.MustParse("3408bf2f-c298-4fae-83fe-16986c38be34"),
		Url:         "https://github.com/lariv-in/benchmarks/lariv-benchmark",
		Dependencies: []core.PluginMeta{
			{
				Name:        "lariv.pgdb",
				Version:     "v0.0.1",
				Fingerprint: uuid.MustParse("cd31135f-df64-4153-bdba-e6b7046de967"),
				Url:         "https://github.com/lariv-in/lariv/plugins/pgdb",
			},
			{
				Name:        "lariv.migration",
				Version:     "v0.0.1",
				Fingerprint: uuid.MustParse("4cbeb23e-f98f-4e8c-9452-d5fdb8062881"),
				Url:         "https://github.com/lariv-in/lariv/plugins/migration",
			},
			{
				Name:        "lariv.http_server",
				Version:     "v0.0.1",
				Fingerprint: uuid.MustParse("13d02b15-5b90-45f4-9530-8531cd408486"),
				Url:         "https://github.com/lariv-in/lariv/plugins/http_server",
			},
		},
		Register: []core.Phase{
			{
				PhaseInterface: registerPhase{},
				PhaseMeta:      RegisterPhaseMeta,
				Dependencies: []core.PhaseMeta{
					pgdblib.ProvidePgDBPhaseMeta,
					migrationlib.ProvideMigrationPhaseMeta,
					httpserverlib.ProvideRoutesPhaseMeta,
				},
			},
		},
	}
}

type registerPhase struct{}

func (registerPhase) Begin(app *core.App) error {
	app.SetItem(articleModel, "models", "benchmark", "article")
	if err := installMigrations(app); err != nil {
		return err
	}
	return installRoutes(app)
}

func (registerPhase) End(*core.App) error {
	return nil
}

func installRoutes(app *core.App) error {
	initTaskWorkers()

	specs := []struct {
		name    string
		method  string
		path    string
		handler func(*core.App) (http.Handler, error)
	}{
		{"articles_list_slash", httpserverlib.MethodGet, "/api/articles/", makeListArticles},
		{"articles_list", httpserverlib.MethodGet, "/api/articles", makeListArticles},
		{"articles_create_slash", httpserverlib.MethodPost, "/api/articles/", makeCreateArticle},
		{"articles_create", httpserverlib.MethodPost, "/api/articles", makeCreateArticle},
		{"articles_detail_slash", httpserverlib.MethodGet, "/api/articles/{id}/", makeGetArticle},
		{"articles_detail", httpserverlib.MethodGet, "/api/articles/{id}", makeGetArticle},
		{"articles_update_slash", httpserverlib.MethodPut, "/api/articles/{id}/", makeUpdateArticle},
		{"articles_update", httpserverlib.MethodPut, "/api/articles/{id}", makeUpdateArticle},
		{"articles_delete_slash", httpserverlib.MethodDelete, "/api/articles/{id}/", makeDeleteArticle},
		{"articles_delete", httpserverlib.MethodDelete, "/api/articles/{id}", makeDeleteArticle},
		{"truncate_slash", httpserverlib.MethodPost, "/api/truncate/", makeTruncate},
		{"truncate", httpserverlib.MethodPost, "/api/truncate", makeTruncate},
		{"counter_slash", httpserverlib.MethodPost, "/api/counter/", makeCounter},
		{"counter", httpserverlib.MethodPost, "/api/counter", makeCounter},
		{"task_submit_slash", httpserverlib.MethodPost, "/api/task/", makeSubmitTask},
		{"task_submit", httpserverlib.MethodPost, "/api/task", makeSubmitTask},
		{"task_status_slash", httpserverlib.MethodGet, "/api/task/{id}/", makeTaskStatus},
		{"task_status", httpserverlib.MethodGet, "/api/task/{id}", makeTaskStatus},
		{"ws_slash", httpserverlib.MethodGet, "/api/ws/", makeWS},
		{"ws", httpserverlib.MethodGet, "/api/ws", makeWS},
	}

	for _, s := range specs {
		if _, err := httpserverlib.Mount(app, "benchmark", s.name, s.method, s.path, s.handler); err != nil {
			return err
		}
	}
	return nil
}
