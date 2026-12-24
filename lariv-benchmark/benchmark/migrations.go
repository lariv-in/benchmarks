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
				`CREATE TABLE IF NOT EXISTS articles (
					id bigserial PRIMARY KEY,
					title text NOT NULL,
					content text NOT NULL DEFAULT '',
					created_at timestamptz NOT NULL DEFAULT now(),
					updated_at timestamptz NOT NULL DEFAULT now()
				)`,
			}
			trgm, err := articleModel.TrigramIndexSQL(articleTitle)
			if err != nil {
				return err
			}
			// Execute extension first so public.gin_trgm_ops exists before index creation.
			stmts = append([]string{trgm[0]}, stmts...)
			stmts = append(stmts, trgm[1:]...)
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
