/* DuckDB 2 has its functions in extensions, and a program that links them has to name them before it opens a database.
 * This runs before main. The declarations are the ones of duckdb_static_extension.h. */
#include <stdint.h>

typedef struct duckdb_extension_descriptor duckdb_extension_descriptor;
int32_t duckdb_register_static_extension(int32_t (*describe)(duckdb_extension_descriptor *));

int32_t duckdb_extension_core_functions_describe(duckdb_extension_descriptor *);
int32_t duckdb_extension_parquet_describe(duckdb_extension_descriptor *);
int32_t duckdb_extension_json_describe(duckdb_extension_descriptor *);

/* If one of them fails, opening a database fails later and says why. */
__attribute__((constructor)) static void dragonfly_register_extensions(void) {
    duckdb_register_static_extension(duckdb_extension_core_functions_describe);
    duckdb_register_static_extension(duckdb_extension_parquet_describe);
    duckdb_register_static_extension(duckdb_extension_json_describe);
}
