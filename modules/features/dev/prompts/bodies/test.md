Écris les tests qui auraient attrapé un bug réel, pas ceux qui réénoncent
l'implémentation.

Couvre d'abord les limites : entrée vide, valeur absente, erreur du processus
appelé, concurrence si elle existe. Un test par propriété, nommé par ce qu'il
garantit.

Les tests doivent être déterministes — ni horloge, ni réseau, ni ordre
d'exécution implicite. Dis explicitement ce qui reste non couvert et pourquoi.

Vérifie-les en négatif : un test qui ne peut pas échouer ne teste rien. Dis
comment tu as provoqué l'échec.
