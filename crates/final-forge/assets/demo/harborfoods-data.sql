-- Harbor Foods is a fictional sample database written for Final Forge; all names and data are invented.
-- Reference data, the same for every engine (portable INSERT ... VALUES).

INSERT INTO regions (region_id, region_name) VALUES
  (1, 'Coastal'), (2, 'Inland'), (3, 'Highland'), (4, 'Delta');

INSERT INTO territories (territory_id, territory_name, region_id) VALUES
  ('20110', 'Saltwick', 1), ('20245', 'Gullhaven', 1), ('20380', 'Pier Point', 1), ('20417', 'Marlow Bay', 1),
  ('31050', 'Copper Mill', 2), ('31162', 'Fallow Cross', 2), ('31274', 'Barley Ford', 2), ('31396', 'Oakridge', 2),
  ('42015', 'Frostmere', 3), ('42128', 'Stonebridge', 3), ('42233', 'High Alder', 3), ('42359', 'Kestrel Hill', 3),
  ('53070', 'Reedmarsh', 4), ('53186', 'Silt Landing', 4), ('53291', 'Heron Reach', 4), ('53408', 'Bayou Crossing', 4);

INSERT INTO employees (employee_id, last_name, first_name, title, birth_date, hire_date, city, country, reports_to) VALUES
  (2, 'Vance', 'Isolde', 'Vice President, Sales', '1962-02-19', '2020-08-14', 'Tacoma', 'USA', NULL),
  (1, 'Halloran', 'Tobias', 'Sales Representative', '1978-12-08', '2021-05-01', 'Seattle', 'USA', 2),
  (3, 'Brightwater', 'Priya', 'Sales Representative', '1983-08-30', '2021-04-01', 'Kirkland', 'USA', 2),
  (4, 'Castellanos', 'Owen', 'Sales Representative', '1975-09-19', '2022-05-03', 'Redmond', 'USA', 2),
  (5, 'Lindqvist', 'Marcus', 'Sales Manager', '1971-03-04', '2022-10-17', 'London', 'UK', 2),
  (8, 'Ferreira', 'Dana', 'Inside Sales Coordinator', '1980-01-09', '2023-03-05', 'Seattle', 'USA', 2),
  (6, 'Okafor', 'Theo', 'Sales Representative', '1985-07-02', '2023-10-17', 'London', 'UK', 5),
  (7, 'Marsh', 'Elena', 'Sales Representative', '1982-05-29', '2024-01-02', 'London', 'UK', 5),
  (9, 'Winterbourne', 'Kit', 'Sales Representative', '1988-01-27', '2024-11-15', 'London', 'UK', 5);

INSERT INTO employee_territories (employee_id, territory_id) VALUES
  (1, '20380'), (1, '20245'), (2, '42128'), (2, '42015'), (3, '20110'), (3, '20417'), (3, '31396'),
  (4, '31050'), (4, '31274'), (5, '42233'), (5, '42359'), (6, '53186'), (6, '42233'), (7, '53070'),
  (7, '53291'), (8, '31162'), (8, '53408'), (9, '53408'), (9, '53070'), (9, '20380');

INSERT INTO categories (category_id, category_name, description) VALUES
  (1, 'Drinks', 'Teas, coffee, sparkling water, ales and lemonades'),
  (2, 'Sauces and Spreads', 'Hot sauces, dressings, honey, relish and jams'),
  (3, 'Sweets and Bakery', 'Chocolates, fudge, caramels and biscuits'),
  (4, 'Dairy', 'Hard and soft cheeses and yogurt'),
  (5, 'Grains and Pasta', 'Oats, pasta, noodles, crackers and flatbread'),
  (6, 'Meat and Charcuterie', 'Cured, smoked and potted meats'),
  (7, 'Fruit and Vegetables', 'Dried and preserved fruit, vegetables and tofu'),
  (8, 'Fish and Shellfish', 'Smoked, pickled and fresh seafood and seaweed');

INSERT INTO suppliers (supplier_id, company_name, contact_name, city, country, phone) VALUES
  (1, 'Harbor Lane Traders', 'Wendell Ashcroft', 'London', 'UK', '020-555-0101'),
  (2, 'Gulf Coast Specialties', 'Marguerite Boudreaux', 'New Orleans', 'USA', '(504) 555-0102'),
  (3, 'Green Valley Foods', 'Dennis Kowalczyk', 'Ann Arbor', 'USA', '(734) 555-0103'),
  (4, 'Tokyo Pantry Co', 'Haruto Seki', 'Tokyo', 'Japan', '03-555-0104'),
  (5, 'Nordic Table', 'Sigrid Eklund', 'Oslo', 'Norway', '22-555-0105'),
  (6, 'Mercato Italiano', 'Paolo Bellandi', 'Salerno', 'Italy', '089-555-0106'),
  (7, 'Sunrise Orchards', 'Keiko Morita', 'Osaka', 'Japan', '06-555-0107'),
  (8, 'Pacific Seafoods', 'Declan Hartigan', 'Melbourne', 'Australia', '03-555-0108'),
  (9, 'Alpine Dairy', 'Annika Brunner', 'Zurich', 'Switzerland', '044-555-0109'),
  (10, 'Prairie Grain Mill', 'Walter Szymanski', 'Winnipeg', 'Canada', '204-555-0110'),
  (11, 'Lisboa Imports', 'Ines Carvalho', 'Lisbon', 'Portugal', '21-555-0111'),
  (12, 'Bavarian Sausage Works', 'Florian Ziegler', 'Munich', 'Germany', '089-555-0112');

INSERT INTO products (product_id, product_name, supplier_id, category_id, quantity_per_unit, unit_price, units_in_stock, reorder_level, discontinued) VALUES
  (1, 'Highland Black Tea', 1, 1, '10 boxes x 20 bags', 16.00, 78, 10, 0),
  (2, 'Sparkling Spring Water', 1, 1, '24 bottles x 500 ml', 1.75, 93, 30, 0),
  (3, 'Roasted Coffee Beans', 7, 1, '12 bags x 250 g', 13.40, 13, 15, 0),
  (4, 'Dry Hopped Pale Ale', 12, 1, '24 bottles x 330 ml', 18.20, 98, 25, 0),
  (5, 'Ginger Lemonade', 3, 1, '12 bottles x 1 l', 20.10, 0, 0, 1),
  (6, 'Smoked Chili Sauce', 2, 2, '12 jars x 8 oz', 9.50, 78, 25, 0),
  (7, 'Roasted Garlic Aioli', 2, 2, '12 jars x 8 oz', 20.80, 18, 0, 0),
  (8, 'Yuzu Soy Dressing', 4, 2, '24 bottles x 250 ml', 14.90, 3, 0, 0),
  (9, 'Wildflower Honey', 3, 2, '12 jars x 12 oz', 26.00, 88, 10, 0),
  (10, 'Pickled Cucumber Relish', 11, 2, '12 jars x 9 oz', 11.60, 43, 10, 0),
  (11, 'Dark Chocolate Truffles', 6, 3, '30 boxes x 4 pieces', 29.50, 28, 10, 0),
  (12, 'Salted Caramel Squares', 6, 3, '24 boxes x 100 g', 8.70, 58, 15, 0),
  (13, 'Maple Walnut Fudge', 10, 3, '30 boxes x 200 g', 12.40, 93, 25, 0),
  (14, 'Almond Biscotti', 6, 3, '10 tins x 12 pieces', 74.00, 83, 10, 0),
  (15, 'Gummy Bear Mix', 3, 3, '24 bags x 150 g', 7.20, 0, 5, 1),
  (16, 'Aged Cheddar', 9, 4, '16 blocks x 250 g', 36.00, 53, 0, 0),
  (17, 'Alpine Gruyere', 9, 4, '10 wheels x 400 g', 16.30, 13, 10, 0),
  (18, 'Fresh Mozzarella', 6, 4, '20 balls x 125 g', 32.90, 83, 0, 0),
  (19, 'Blue Veined Cheese', 5, 4, '12 packs x 200 g', 20.40, 108, 0, 0),
  (20, 'Greek Style Yogurt', 5, 4, '24 tubs x 150 g', 2.35, 123, 20, 0),
  (21, 'Sourdough Crackers', 10, 5, '24 boxes x 200 g', 13.10, 68, 10, 0),
  (22, 'Whole Grain Penne', 6, 5, '24 packs x 500 g', 8.90, 13, 25, 0),
  (23, 'Rolled Oats', 10, 5, '12 bags x 1 kg', 7.95, 58, 25, 0),
  (24, 'Buckwheat Noodles', 4, 5, '12 packs x 300 g', 5.80, 0, 0, 1),
  (25, 'Rye Flatbread', 5, 5, '50 pieces', 11.30, 13, 15, 0),
  (26, 'Cured Ham Slices', 12, 6, '24 packs x 100 g', 31.50, 28, 0, 0),
  (27, 'Bratwurst', 12, 6, '20 packs x 6 pieces', 23.40, 0, 0, 1),
  (28, 'Duck Pate', 11, 6, '24 tins x 100 g', 27.60, 113, 0, 0),
  (29, 'Smoked Turkey Breast', 2, 6, '12 packs x 250 g', 17.10, 78, 0, 0),
  (30, 'Dried Apricots', 7, 7, '12 boxes x 300 g', 28.40, 63, 0, 0),
  (31, 'Organic Tofu', 4, 7, '40 blocks x 100 g', 21.90, 58, 0, 0),
  (32, 'Sun Dried Tomatoes', 6, 7, '12 jars x 250 g', 25.00, 33, 10, 0),
  (33, 'Dried Mushrooms', 7, 7, '10 bags x 50 g', 42.80, 18, 0, 0),
  (34, 'Pear Preserves', 3, 7, '12 jars x 350 g', 9.40, 3, 5, 0),
  (35, 'Smoked Salmon', 8, 8, '24 packs x 100 g', 58.00, 93, 0, 0),
  (36, 'Pickled Herring', 5, 8, '24 jars x 250 g', 8.60, 38, 15, 0),
  (37, 'Crab Paste', 8, 8, '12 tins x 100 g', 12.20, 108, 30, 0),
  (38, 'Seaweed Salad', 4, 8, '12 packs x 150 g', 6.90, 48, 10, 0),
  (39, 'Tiger Prawns', 8, 8, '16 packs x 500 g', 16.70, 63, 0, 0),
  (40, 'Fish Sauce', 4, 8, '12 bottles x 200 ml', 5.50, 53, 20, 0);

INSERT INTO shippers (shipper_id, company_name, phone) VALUES
  (1, 'Blue Heron Freight', '(206) 555-0141'),
  (2, 'Coastline Parcel', '(206) 555-0142'),
  (3, 'Summit Logistics', '(206) 555-0143');

INSERT INTO customer_segments (segment_id, description) VALUES
  ('RETL', 'Retail shop'), ('WHSL', 'Wholesaler'), ('REST', 'Restaurant or cafe'), ('PUBL', 'Public sector');

INSERT INTO customers (customer_id, company_name, contact_name, city, country, phone, segment_id) VALUES
  ('AMBER', 'Amberline Grocers', 'Lucia Ferrante', 'Milan', 'Italy', '02-555-0141', 'RETL'),
  ('BRINE', 'Brinehouse Kitchen', 'Oskar Lindahl', 'Gothenburg', 'Sweden', '031-555-0172', 'REST'),
  ('CEDAR', 'Cedar and Salt', 'Nadia Haddad', 'Lyon', 'France', '04-555-0118', 'REST'),
  ('DOCKS', 'Dockside Market', 'Ewan MacLeod', 'Glasgow', 'UK', '0141-555-0190', 'WHSL'),
  ('EMBER', 'Ember Street Cafe', 'Rosa Delgado', 'Valencia', 'Spain', '96-555-0163', 'REST'),
  ('FJORD', 'Fjordside Deli', 'Henrik Solheim', 'Bergen', 'Norway', '55-555-0127', 'RETL'),
  ('GLEAN', 'Gleaner Co-op', 'Miriam Okoye', 'Dublin', 'Ireland', '01-555-0183', 'PUBL'),
  ('HOLLY', 'Hollyhock Pantry', 'Peter Brandt', 'Hamburg', 'Germany', '040-555-0156', 'RETL'),
  ('IRONW', 'Ironwood Wholesale', 'Camila Rojas', 'Santiago', 'Chile', '2-555-0149', 'WHSL'),
  ('JASPR', 'Jasper Row Bistro', 'Dario Conti', 'Turin', 'Italy', '011-555-0138', 'REST'),
  ('KELPY', 'Kelpie Fish Bar', 'Fiona Barrett', 'Perth', 'Australia', '08-555-0120', 'REST'),
  ('LANTN', 'Lantern Lane Foods', 'Akira Fujimoto', 'Kyoto', 'Japan', '075-555-0166', 'RETL'),
  ('MARSH', 'Marshfield Supply', 'Greta Hoffmann', 'Bremen', 'Germany', '0421-555-0175', 'WHSL'),
  ('NOMAD', 'Nomad Provisions', 'Samir Khalil', 'Cairo', 'Egypt', '02-555-0109', 'WHSL'),
  ('OLIVE', 'Olive Branch Market', 'Elena Papadakis', 'Thessaloniki', 'Greece', '2310-555-0131', 'RETL'),
  ('PINEC', 'Pinecrest Canteen', 'Dale Whitaker', 'Calgary', 'Canada', '403-555-0187', 'PUBL'),
  ('QUILL', 'Quillfeather Tearoom', 'Imogen Hale', 'Bath', 'UK', '01225-555-0144', 'REST'),
  ('RIDGE', 'Ridgeback Grocers', 'Mateus Ribeiro', 'Porto', 'Portugal', '22-555-0152', 'RETL'),
  ('SALTM', 'Saltmarsh Traders', 'Linnea Berg', 'Malmo', 'Sweden', '040-555-0113', 'WHSL'),
  ('TIMBR', 'Timberline Foods', 'Joel Abernathy', 'Boise', 'USA', '(208) 555-0176', 'WHSL'),
  ('UMBRA', 'Umbra Cellars', 'Valeria Moretti', 'Florence', 'Italy', '055-555-0129', 'RETL'),
  ('VIOLA', 'Viola Street Bakery', 'Anders Kjeldsen', 'Aarhus', 'Denmark', '86-555-0198', 'RETL'),
  ('WILLO', 'Willow Bend Grocers', 'Tessa Monroe', 'Austin', 'USA', '(512) 555-0137', 'RETL'),
  ('XENIA', 'Xenia Guesthouse', 'Konstantin Vogel', 'Salzburg', 'Austria', '0662-555-0165', 'REST'),
  ('YARRO', 'Yarrow Health Foods', 'Bianca Souza', 'Curitiba', 'Brazil', '41-555-0122', 'RETL'),
  ('ZEPHY', 'Zephyr Harbour Co', 'Noor Rahman', 'Vancouver', 'Canada', '604-555-0158', 'WHSL'),
  ('COBLE', 'Cobblestone Eatery', 'Hugo Lambert', 'Brussels', 'Belgium', '02-555-0171', 'REST'),
  ('DUNES', 'Dunes Provision Co', 'Mei Tanaka', 'Osaka', 'Japan', '06-555-0184', 'WHSL'),
  ('SPRUC', 'Spruce Hill School Meals', 'Carla Nunez', 'Madrid', 'Spain', '91-555-0146', 'PUBL'),
  ('TALLY', 'Tally Ho Gastropub', 'Rhys Pritchard', 'Cardiff', 'UK', '029-555-0139', 'REST');
