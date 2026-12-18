#!/usr/bin/env bash
# Local PostgreSQL 17 and MySQL for Final Forge's server-engine tests: user space, localhost only.
#   dbservers.sh start|stop|status|env|init|seed [fixtures-dir]
# `env` prints the CCL_TEST_PG / CCL_TEST_MYSQL / CCL_TEST_ODBC exports to eval:
#   eval "$(~/tools/dbservers.sh env)"
T=$HOME/tools/dbservers
PG=$T/pg; MY=$T/my
PGDATA=$T/data/pg; MYDATA=$T/data/mysql
PGPORT=${RS_PG_PORT:-55432}; MYPORT=${RS_MYSQL_PORT:-53306}
ODBCDIR=$T/etc
case "$1" in
init)
  mkdir -p "$T/data" "$ODBCDIR" "$T/run"
  [ -d "$PGDATA" ] || "$PG/bin/initdb" -D "$PGDATA" -U ccl --auth=trust -E UTF8 >/dev/null
  if [ ! -d "$MYDATA" ]; then "$MY/bin/mysqld" --no-defaults --initialize-insecure --datadir="$MYDATA" --basedir="$MY" >/dev/null 2>&1; fi
  cat > "$ODBCDIR/odbcinst.ini" <<EOF2
[PostgreSQL]
Description=psqlODBC
Driver=$PG/lib/psqlodbcw.so
EOF2
  ;;
start)
  "$0" init
  "$PG/bin/pg_ctl" -D "$PGDATA" -o "-p $PGPORT -k $T/run -c listen_addresses=127.0.0.1" -l "$T/data/pg.log" -w start >/dev/null
  "$MY/bin/mysqld" --no-defaults --datadir="$MYDATA" --basedir="$MY" --port=$MYPORT --bind-address=127.0.0.1 \
     --socket="$T/run/mysql.sock" --mysqlx=OFF --pid-file="$T/run/mysqld.pid" --log-error="$T/data/mysql.log" >/dev/null 2>&1 &
  for i in $(seq 60); do "$MY/bin/mysqladmin" --no-defaults -h127.0.0.1 -P$MYPORT -uroot ping >/dev/null 2>&1 && break; sleep 1; done
  "$PG/bin/psql" -h 127.0.0.1 -p $PGPORT -U ccl -d postgres -tc "select 1 from pg_database where datname='ccl_test'" | grep -q 1 || "$PG/bin/createdb" -h 127.0.0.1 -p $PGPORT -U ccl ccl_test
  "$MY/bin/mysql" --no-defaults -h127.0.0.1 -P$MYPORT -uroot -e "create database if not exists ccl_test; create user if not exists 'ccl'@'%' identified by 'ccl'; grant all on *.* to 'ccl'@'%';" 
  ;;
seed)
  F=${2:-$HOME/code/RustStudio/ide/tests/fixtures}
  "$PG/bin/psql" -h 127.0.0.1 -p $PGPORT -U ccl -d ccl_test -q -v ON_ERROR_STOP=1 -f "$F/shop-postgres.sql" 2>&1 | grep -v NOTICE
  "$MY/bin/mysql" --no-defaults -h127.0.0.1 -P$MYPORT -uroot ccl_test < "$F/shop-mysql.sql"
  ;;
stop)
  "$PG/bin/pg_ctl" -D "$PGDATA" -m fast stop >/dev/null 2>&1
  [ -f "$T/run/mysqld.pid" ] && kill "$(cat "$T/run/mysqld.pid")" 2>/dev/null
  ;;
status)
  "$PG/bin/pg_ctl" -D "$PGDATA" status 2>&1 | head -1
  "$MY/bin/mysqladmin" --no-defaults -h127.0.0.1 -P$MYPORT -uroot ping 2>&1 | head -1
  ;;
env)
  echo "export CCL_TEST_PG='host=127.0.0.1 port=$PGPORT dbname=ccl_test user=ccl password='"
  echo "export CCL_TEST_MYSQL='host=127.0.0.1 port=$MYPORT dbname=ccl_test user=ccl password=ccl'"
  echo "export ODBCSYSINI=$ODBCDIR"
  echo "export CCL_TEST_ODBC='Driver={PostgreSQL};Server=127.0.0.1;Port=$PGPORT;Database=ccl_test;Uid=ccl;Pwd=;'"
  ;;
*) echo "usage: $0 init|start|stop|status|env"; exit 2;;
esac
