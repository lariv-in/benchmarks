package benchmark

import (
	"context"
	"errors"

	"github.com/jackc/pgx/v5"
	"github.com/lariv-in/lariv/core"
	migrationlib "github.com/lariv-in/lariv/plugins/migration/lib"
)

func installMigrations(app *core.App) error {
	reg, ok := app.GetItem[*migrationlib.Registry]("migrations")
	if !ok || reg == nil {
		return errors.New("migrations registry not found on app bus")
	}

	reg.Add("benchmark", migrationlib.Migration{
		Name:    "create_articles",
		Version: 1,
		Up: func(ctx context.Context, tx pgx.Tx) error {
			stmts := []string{
				`CREATE EXTENSION IF NOT EXISTS pg_trgm WITH SCHEMA public`,
				`CREATE TABLE IF NOT EXISTS articles (
					id bigserial PRIMARY KEY,
					title text NOT NULL,
					content text NOT NULL DEFAULT '',
					created_at timestamptz NOT NULL DEFAULT now(),
					updated_at timestamptz NOT NULL DEFAULT now()
				)`,
				`CREATE INDEX IF NOT EXISTS articles_title_trgm ON articles USING gin (title public.gin_trgm_ops)`,
			}
			for _, stmt := range stmts {
				if _, err := tx.Exec(ctx, stmt); err != nil {
					return err
				}
			}
			return nil
		},
		Down: func(ctx context.Context, tx pgx.Tx) error {
			_, err := tx.Exec(ctx, `DROP TABLE IF EXISTS articles`)
			return err
		},
	})
	return nil
}
