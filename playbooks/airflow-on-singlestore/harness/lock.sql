-- The two stand-ins of adapter/init_airflow.sql, for the throwaway database airflow_test.
USE airflow_test;
DELIMITER //
CREATE OR REPLACE FUNCTION GET_LOCK(name TEXT, seconds INT) RETURNS INT AS
BEGIN
  RETURN 1;
END //
CREATE OR REPLACE FUNCTION RELEASE_LOCK(name TEXT) RETURNS INT AS
BEGIN
  RETURN 1;
END //
DELIMITER ;
